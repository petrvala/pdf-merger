use clap::{Parser, Subcommand};
use pdf_merger::PdfMerger;
use std::path::PathBuf;
use std::process;

#[derive(Parser)]
#[command(name = "pdf_merger")]
#[command(about = "Merge PDF files with an append PDF")]
#[command(long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Merge a single PDF file
    Single {
        /// Path to the input PDF file to merge
        #[arg(short, long)]
        input: PathBuf,

        /// Path to the PDF file to append
        #[arg(short, long)]
        append: PathBuf,

        /// Output directory for merged PDF
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Merge all PDF files in a directory
    Directory {
        /// Input directory containing PDF files (if not specified, uses output directory)
        #[arg(short, long)]
        directory: Option<PathBuf>,

        /// Path to the PDF file to append
        #[arg(short, long)]
        append: PathBuf,

        /// Output directory for merged PDFs
        #[arg(short, long)]
        output: PathBuf,
    },
}

fn main() {
    let cli = Cli::parse();

    let result = match cli.command {
        Commands::Single { input, append, output } => {
            println!("Merging single file: {:?}", input);

            match PdfMerger::new(&output, &append) {
                Ok(merger) => {
                    match merger.merge_single_file(&input) {
                        Ok(_) => {
                            println!("Single file merge completed successfully!");
                            Ok(())
                        }
                        Err(e) => Err(e),
                    }
                }
                Err(e) => Err(e),
            }
        }
        Commands::Directory { directory, append, output } => {
            if let Some(ref dir) = directory {
                println!("Merging all PDFs in directory: {:?}", dir);
            } else {
                println!("Merging all PDFs in output directory: {:?}", output);
            }

            match PdfMerger::new(&output, &append) {
                Ok(merger) => {
                    match merger.merge_directory(directory.as_ref()) {
                        Ok(_) => {
                            println!("Directory merge completed successfully!");
                            Ok(())
                        }
                        Err(e) => Err(e),
                    }
                }
                Err(e) => Err(e),
            }
        }
    };

    if let Err(e) = result {
        eprintln!("Error: {}", e);
        process::exit(1);
    }
}
