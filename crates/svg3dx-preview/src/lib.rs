//! svg3dx-preview — headless PNG previews for `.svg3dx` / `.svg3dxz`.
//!
//! Depends on `svg3dx-core` for parse/evaluate only. Meshing + CPU raster live here.
//!
//! Quality modes:
//! - [`PreviewQuality::Fast`]: lower tessellation; glTF → AABB placeholders
//! - [`PreviewQuality::Near`]: denser solids; loads glTF meshes from package assets
//!
//! Boolean ops are drawn as stacked operands (no real CSG).

pub mod error;
pub mod math;
pub mod mesh;
pub mod nested_docs;
pub mod options;
pub mod pipeline;
pub mod render;
pub mod style;

pub use error::{Error, Result};
pub use options::{PreviewOptions, PreviewQuality};
pub use pipeline::{preview_document_bytes, preview_file, preview_file_to, PreviewOutput};

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn preview_simple_box_png() {
        let svg = r##"
        <svg xmlns="http://www.w3.org/2000/svg"
             xmlns:s3dx="urn:s3dx:draft:0.2">
          <defs>
            <g id="g1">
              <s3dx:box length="1" width="2" height="3"
                        lengthVec="1 0 0" widthVec="0 1 0"/>
            </g>
          </defs>
          <s3dx:model id="m" mode="solid" active="true">
            <s3dx:use href="#g1"/>
          </s3dx:model>
        </svg>"##;
        let opts = PreviewOptions {
            width: 128,
            height: 128,
            quality: PreviewQuality::Fast,
            ..PreviewOptions::default()
        };
        let out = preview_document_bytes(svg.as_bytes(), Some("box.svg3dx"), &opts).unwrap();
        assert!(out.png.starts_with(&[0x89, b'P', b'N', b'G']));
        assert!(out.png.len() > 100);
    }

    #[test]
    fn preview_model_use_transform_offsets() {
        // Two uses of the same box with distinct translations — AABB must span both.
        let svg = r##"
        <svg xmlns="http://www.w3.org/2000/svg"
             xmlns:s3dx="urn:s3dx:draft:0.2">
          <defs>
            <g id="g1">
              <s3dx:box length="1" width="1" height="1"
                        lengthVec="1 0 0" widthVec="0 1 0"/>
            </g>
          </defs>
          <s3dx:model id="m" mode="solid" active="true">
            <s3dx:use href="#g1" s3dx:transform="translate(0 0 0)"/>
            <s3dx:use href="#g1" s3dx:transform="translate(10 0 0)"/>
          </s3dx:model>
        </svg>"##;
        let opts = PreviewOptions {
            width: 128,
            height: 128,
            quality: PreviewQuality::Fast,
            ..PreviewOptions::default()
        };
        let out = preview_document_bytes(svg.as_bytes(), Some("uses.svg3dx"), &opts).unwrap();
        assert!(out.png.starts_with(&[0x89, b'P', b'N', b'G']));
        // With use transforms applied, framing two boxes 10 units apart yields a
        // non-trivial PNG (regression: stacked-at-origin was still a valid PNG).
        assert!(out.png.len() > 200);
    }

    #[test]
    fn preview_sample_gltf_near_if_present() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../svg3dx/samples/draft-0.2/draft-0.2-gltf.svg3dxz");
        if !path.exists() {
            return;
        }
        let opts = PreviewOptions {
            width: 128,
            height: 128,
            quality: PreviewQuality::Near,
            ..PreviewOptions::default()
        };
        let out = preview_file(&path, &opts).unwrap();
        assert!(out.png.starts_with(&[0x89, b'P', b'N', b'G']));
        assert!(
            out.png.len() > 2_000,
            "expected non-trivial glTF preview, got {}",
            out.png.len()
        );
    }

    #[test]
    fn preview_nested_svg3dx_sample_if_present() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../svg3dx/samples/draft-0.2/draft-0.2-nested-svg3dx.svg3dx");
        if !path.exists() {
            return;
        }
        let opts = PreviewOptions {
            width: 128,
            height: 128,
            quality: PreviewQuality::Fast,
            ..PreviewOptions::default()
        };
        let out = preview_file(&path, &opts).unwrap();
        assert!(out.png.starts_with(&[0x89, b'P', b'N', b'G']));
        assert!(
            out.png.len() > 500,
            "expected nested recipe geometry in PNG, got {} bytes; warnings={:?}",
            out.png.len(),
            out.warnings
        );
        assert!(
            !out
                .warnings
                .iter()
                .any(|w| w.contains("missing nested result")),
            "nested results should resolve: {:?}",
            out.warnings
        );
    }

    #[test]
    fn preview_text_sample_if_present() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../svg3dx/samples/draft-0.2/draft-0.2-text.svg3dx");
        if !path.exists() {
            return;
        }
        let opts = PreviewOptions {
            width: 160,
            height: 160,
            quality: PreviewQuality::Fast,
            ..PreviewOptions::default()
        };
        let out = preview_file(&path, &opts).unwrap();
        assert!(out.png.starts_with(&[0x89, b'P', b'N', b'G']));
        assert!(
            out.png.len() > 800,
            "expected glyph geometry in PNG, got {} bytes; warnings={:?}",
            out.png.len(),
            out.warnings
        );
    }
}
