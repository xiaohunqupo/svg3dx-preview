use std::collections::HashMap;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use svg3dx_preview::{preview_file_to, PreviewOptions, PreviewQuality};

#[derive(Parser, Debug)]
#[command(
    name = "svg3dx-preview-cli",
    about = "Generate PNG previews for .svg3dx / .svg3dxz documents"
)]
struct Args {
    /// Input .svg3dx or .svg3dxz
    input: PathBuf,

    /// Output PNG path
    #[arg(short, long)]
    output: PathBuf,

    /// Quality: fast | near
    #[arg(long, default_value = "fast")]
    quality: String,

    /// Square size (sets both width and height)
    #[arg(long, default_value_t = 512)]
    size: u32,

    /// Width (overrides --size)
    #[arg(long)]
    width: Option<u32>,

    /// Height (overrides --size)
    #[arg(long)]
    height: Option<u32>,

    /// Active model id
    #[arg(long)]
    model: Option<String>,

    /// External param as key=value (repeatable)
    #[arg(long = "param", value_name = "KEY=VALUE")]
    params: Vec<String>,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let quality = match PreviewQuality::parse(&args.quality) {
        Some(q) => q,
        None => {
            eprintln!("unknown --quality {:?} (use fast|near)", args.quality);
            return ExitCode::from(2);
        }
    };

    let mut params = HashMap::new();
    for p in &args.params {
        let Some((k, v)) = p.split_once('=') else {
            eprintln!("invalid --param {p:?} (expected KEY=VALUE)");
            return ExitCode::from(2);
        };
        params.insert(k.to_string(), v.to_string());
    }

    let opts = PreviewOptions {
        quality,
        width: args.width.unwrap_or(args.size).max(1),
        height: args.height.unwrap_or(args.size).max(1),
        background: PreviewOptions::default().background,
        params,
        model: args.model,
    };

    match preview_file_to(&args.input, &args.output, &opts) {
        Ok(out) => {
            for w in &out.warnings {
                eprintln!("warning: {w}");
            }
            eprintln!(
                "wrote {} ({}x{}, {:?})",
                args.output.display(),
                opts.width,
                opts.height,
                opts.quality
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
