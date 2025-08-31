use anyhow::{Context, Result};
use lopdf::{Document, Object, ObjectId, Dictionary, dictionary};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub struct PdfMerger {
    output_dir: PathBuf,
    append_pdf_path: PathBuf,
    append_pdf: Document,
}

impl PdfMerger {
    pub fn new<P: AsRef<Path>>(output_dir: P, append_pdf_path: P) -> Result<Self> {
        let output_dir = output_dir.as_ref().to_path_buf();
        let append_pdf_path = append_pdf_path.as_ref().to_path_buf();

        // Create output directory if it doesn't exist
        if !output_dir.exists() {
            fs::create_dir_all(&output_dir)
                .with_context(|| format!("Failed to create output directory: {:?}", output_dir))?;
        }

        // Load the append PDF
        let append_pdf = Document::load(&append_pdf_path)
            .with_context(|| format!("Failed to load append PDF: {:?}", append_pdf_path))?;

        Ok(Self {
            output_dir,
            append_pdf_path,
            append_pdf,
        })
    }

    pub fn merge_single_file<P: AsRef<Path>>(&self, input_pdf_path: P) -> Result<()> {
        let input_path = input_pdf_path.as_ref();

        if !input_path.exists() {
            return Err(anyhow::anyhow!("Input PDF file not found: {:?}", input_path));
        }

        println!("Processing single file: {:?}", input_path);
        self.merge_pdf(input_path)
    }

    pub fn merge_directory<P: AsRef<Path>>(&self, input_dir: Option<P>) -> Result<()> {
        let search_dir = match input_dir {
            Some(dir) => dir.as_ref().to_path_buf(),
            None => self.output_dir.clone(),
        };

        if !search_dir.exists() {
            return Err(anyhow::anyhow!("Input directory not found: {:?}", search_dir));
        }

        let pdf_files = self.get_pdf_files(&search_dir)?;
        println!("Found {} PDF files in directory: {:?}", pdf_files.len(), search_dir);

        if pdf_files.is_empty() {
            println!("No PDF files found to merge.");
            return Ok(());
        }

        for pdf_path in pdf_files {
            println!("Processing: {:?}", pdf_path);
            if let Err(e) = self.merge_pdf(&pdf_path) {
                eprintln!("Error processing {:?}: {}", pdf_path, e);
                continue;
            }
        }

        Ok(())
    }

    fn merge_pdf(&self, input_pdf_path: &Path) -> Result<()> {
        // Load the input PDF
        let input_pdf = Document::load(input_pdf_path)
            .with_context(|| format!("Failed to load input PDF: {:?}", input_pdf_path))?;

        // Get pages from both documents
        let input_pages = input_pdf.get_pages();
        let append_pages = self.append_pdf.get_pages();

        // Create a new document by starting with the input document
        let mut merged_doc = input_pdf;

        // Get the current maximum object ID in the merged document
        let max_id = merged_doc.max_id + 1;

        // Clone the append PDF and adjust object IDs to avoid conflicts
        let mut append_doc_clone = self.append_pdf.clone();

        // Adjust all object IDs in the append document
        let mut id_mapping = BTreeMap::new();
        let objects_to_copy: Vec<_> = append_doc_clone.objects.keys().cloned().collect();

        for old_id in objects_to_copy {
            let new_id = (max_id + old_id.0, old_id.1);
            id_mapping.insert(old_id, new_id);
        }

        // Update object references in the append document
        for (old_id, new_id) in &id_mapping {
            if let Some(obj) = append_doc_clone.objects.remove(old_id) {
                let updated_obj = self.update_object_references(&obj, &id_mapping);
                append_doc_clone.objects.insert(*new_id, updated_obj);
            }
        }

        // Copy objects from append document to merged document
        for (id, obj) in append_doc_clone.objects {
            merged_doc.objects.insert(id, obj);
        }

        // Update the max_id
        merged_doc.max_id = merged_doc.objects.keys().map(|id| id.0).max().unwrap_or(0);

        // Collect all page object IDs
        let mut all_page_ids = Vec::new();

        // Add input pages
        for (_, page_id) in input_pages {
            all_page_ids.push(page_id);
        }

        // Add append pages (with updated IDs)
        for (_, old_page_id) in append_pages {
            if let Some(&new_page_id) = id_mapping.get(&old_page_id) {
                all_page_ids.push(new_page_id);
            }
        }

        // Create new Pages object
        let pages_dict = dictionary! {
            "Type" => "Pages",
            "Count" => all_page_ids.len() as i64,
            "Kids" => all_page_ids.iter().map(|&id| Object::Reference(id)).collect::<Vec<_>>(),
        };
        let pages_id = merged_doc.add_object(Object::Dictionary(pages_dict));

        // Update parent references for all pages
        for &page_id in &all_page_ids {
            if let Some(Object::Dictionary(ref mut page_dict)) = merged_doc.objects.get_mut(&page_id) {
                page_dict.set("Parent", Object::Reference(pages_id));
            }
        }

        // Update or create catalog
        if let Ok(Object::Reference(catalog_id)) = merged_doc.trailer.get(b"Root") {
            if let Some(Object::Dictionary(ref mut catalog)) = merged_doc.objects.get_mut(&catalog_id) {
                catalog.set("Pages", Object::Reference(pages_id));
            }
        } else {
            // Create new catalog if it doesn't exist
            let catalog_dict = dictionary! {
                "Type" => "Catalog",
                "Pages" => Object::Reference(pages_id),
            };
            let catalog_id = merged_doc.add_object(Object::Dictionary(catalog_dict));
            merged_doc.trailer.set("Root", Object::Reference(catalog_id));
        }

        // Generate output filename
        let input_stem = input_pdf_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("merged");
        let output_filename = format!("{}_full.pdf", input_stem);
        let output_path = self.output_dir.join(output_filename);

        println!("Saving merged PDF: {:?}", output_path);

        // Save the merged document
        merged_doc.save(&output_path)
            .with_context(|| format!("Failed to save merged PDF: {:?}", output_path))?;

        Ok(())
    }

    fn update_object_references(&self, obj: &Object, id_mapping: &BTreeMap<ObjectId, ObjectId>) -> Object {
        match obj {
            Object::Reference(old_id) => {
                if let Some(&new_id) = id_mapping.get(old_id) {
                    Object::Reference(new_id)
                } else {
                    obj.clone()
                }
            }
            Object::Dictionary(dict) => {
                let mut new_dict = Dictionary::new();
                for (key, value) in dict {
                    let updated_value = self.update_object_references(value, id_mapping);
                    new_dict.set(key.clone(), updated_value);
                }
                Object::Dictionary(new_dict)
            }
            Object::Array(arr) => {
                let updated_arr: Vec<Object> = arr.iter()
                    .map(|item| self.update_object_references(item, id_mapping))
                    .collect();
                Object::Array(updated_arr)
            }
            _ => obj.clone(),
        }
    }

    fn get_pdf_files(&self, directory: &Path) -> Result<Vec<PathBuf>> {
        let mut pdf_files = Vec::new();

        for entry in WalkDir::new(directory).into_iter().filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.is_file() {
                if let Some(extension) = path.extension() {
                    if extension.to_string_lossy().to_lowercase() == "pdf" && path != self.append_pdf_path {
                        pdf_files.push(path.to_path_buf());
                    }
                }
            }
        }

        pdf_files.sort();
        Ok(pdf_files)
    }
}