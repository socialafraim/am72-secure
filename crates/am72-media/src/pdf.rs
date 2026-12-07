//! PDF pages rendered inside the player window, straight from memory.
//!
//! The document never touches the disk: the decrypted bytes go from the package
//! overlay into pdfium through `load_pdf_from_byte_vec`, and the page comes back
//! as RGBA pixels for the window to paint.
//!
//! The engine itself is the one file that cannot be loaded from memory (see
//! ADR-0012). It is embedded in the executable and unpacked once into
//! `%LOCALAPPDATA%\UDRM_Runtime\`, checked against its SHA-256, and loaded from
//! there through `SetDllDirectoryW` - never next to the document, so nothing
//! appears on the student's desktop.

use std::path::{Path, PathBuf};

use am72_core::{Am72Error, Code};
use pdfium_render::prelude::{PdfRenderConfig, Pdfium};
use sha2::{Digest, Sha256};

/// The bundled engine, byte for byte from `vendor/pdfium/`.
pub const PDFIUM_DLL: &[u8] = include_bytes!("../../../vendor/pdfium/pdfium.dll");

/// The SHA-256 of [`PDFIUM_DLL`], recorded in `vendor/pdfium/README.md`.
pub const PDFIUM_SHA256: &str = "c77f05e64e9f096bf2f1259cb0223510463c895232e4aa4eca210a4f5c972341";

/// Where the runtime pieces are unpacked: `%LOCALAPPDATA%\UDRM_Runtime\`.
pub fn runtime_dir() -> PathBuf {
    match std::env::var_os("LOCALAPPDATA") {
        Some(base) => PathBuf::from(base).join("UDRM_Runtime"),
        None => std::env::temp_dir().join("UDRM_Runtime"),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Unpack the engine once, verify it, and put its folder on the DLL search path.
///
/// Returns the path of the DLL that was verified.
pub fn ensure_pdfium() -> Result<PathBuf, Am72Error> {
    let dir = runtime_dir();
    std::fs::create_dir_all(&dir).map_err(|_| Am72Error::error(Code::RuntimeUnavailable))?;
    let dll = dir.join("pdfium.dll");

    let current = std::fs::read(&dll).ok();
    let matches = current.as_deref().is_some_and(|bytes| sha256_hex(bytes) == PDFIUM_SHA256);
    if !matches {
        std::fs::write(&dll, PDFIUM_DLL).map_err(|_| Am72Error::error(Code::RuntimeUnavailable))?;
    }

    let written = std::fs::read(&dll).map_err(|_| Am72Error::error(Code::RuntimeUnavailable))?;
    if sha256_hex(&written) != PDFIUM_SHA256 {
        return Err(Am72Error::error(Code::RuntimeUnavailable));
    }

    put_on_dll_path(&dir)?;
    Ok(dll)
}

/// `SetDllDirectoryW`: look in the runtime folder before anywhere else.
#[allow(unsafe_code)]
fn put_on_dll_path(dir: &Path) -> Result<(), Am72Error> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the call.
    let ok = unsafe { windows_sys::Win32::System::LibraryLoader::SetDllDirectoryW(wide.as_ptr()) };
    if ok == 0 {
        return Err(Am72Error::error(Code::RuntimeUnavailable));
    }
    Ok(())
}

/// One page, as the window needs it.
#[derive(Debug, Clone)]
pub struct RenderedPage {
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGBA, four bytes per pixel.
    pub rgba: Vec<u8>,
}

/// Render one page of a PDF held in memory.
pub fn render_page(
    pdf: &[u8],
    page_index: usize,
    target_width: u32,
) -> Result<RenderedPage, Am72Error> {
    let dll = ensure_pdfium()?;
    let bindings =
        Pdfium::bind_to_library(&dll).map_err(|_| Am72Error::error(Code::RuntimeUnavailable))?;
    let pdfium = Pdfium::new(bindings);

    let document = pdfium
        .load_pdf_from_byte_vec(pdf.to_vec(), None)
        .map_err(|_| Am72Error::error(Code::PackageDamaged))?;
    let index = i32::try_from(page_index).map_err(|_| Am72Error::error(Code::PackageDamaged))?;
    let page = document.pages().get(index).map_err(|_| Am72Error::error(Code::PackageDamaged))?;

    let width =
        i32::try_from(target_width.max(320)).map_err(|_| Am72Error::error(Code::PackageDamaged))?;
    let config = PdfRenderConfig::new().set_target_width(width);
    let bitmap =
        page.render_with_config(&config).map_err(|_| Am72Error::error(Code::PackageDamaged))?;

    let width =
        u32::try_from(bitmap.width()).map_err(|_| Am72Error::error(Code::PackageDamaged))?;
    let height =
        u32::try_from(bitmap.height()).map_err(|_| Am72Error::error(Code::PackageDamaged))?;
    Ok(RenderedPage { width, height, rgba: bitmap.as_rgba_bytes().to_vec() })
}

/// How many pages the document has.
pub fn page_count(pdf: &[u8]) -> Result<usize, Am72Error> {
    let dll = ensure_pdfium()?;
    let bindings =
        Pdfium::bind_to_library(&dll).map_err(|_| Am72Error::error(Code::RuntimeUnavailable))?;
    let pdfium = Pdfium::new(bindings);
    let document = pdfium
        .load_pdf_from_byte_vec(pdf.to_vec(), None)
        .map_err(|_| Am72Error::error(Code::PackageDamaged))?;
    Ok(document.pages().len() as usize)
}
