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

/// One unpack at a time, across threads and across two players starting together.
///
/// Without this, two threads can write and load the same file at once, and on
/// Windows loading a file that another thread is replacing fails with a sharing
/// violation - which is exactly how this first showed up in CI.
pub(crate) static UNPACK_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Unpack the engine once, verify it, and put its folder on the DLL search path.
///
/// Returns the path of the DLL that was verified.
pub fn ensure_pdfium() -> Result<PathBuf, Am72Error> {
    let guard = match UNPACK_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };

    let dir = runtime_dir();
    std::fs::create_dir_all(&dir).map_err(|_| Am72Error::error(Code::RuntimeUnavailable))?;
    let dll = dir.join("pdfium.dll");

    let current = std::fs::read(&dll).ok();
    let matches = current.as_deref().is_some_and(|bytes| sha256_hex(bytes) == PDFIUM_SHA256);
    if !matches {
        // Write beside it and rename, so a reader never sees half a file.
        let staging = dir.join("pdfium.dll.new");
        std::fs::write(&staging, PDFIUM_DLL)
            .map_err(|_| Am72Error::error(Code::RuntimeUnavailable))?;
        std::fs::rename(&staging, &dll).map_err(|_| Am72Error::error(Code::RuntimeUnavailable))?;
    }

    let written = std::fs::read(&dll).map_err(|_| Am72Error::error(Code::RuntimeUnavailable))?;
    if sha256_hex(&written) != PDFIUM_SHA256 {
        return Err(Am72Error::error(Code::RuntimeUnavailable));
    }

    put_on_dll_path(&dir)?;
    drop(guard);
    Ok(dll)
}

/// `SetDllDirectoryW`: look in the runtime folder before anywhere else.
#[allow(unsafe_code)]
pub(crate) fn put_on_dll_path(dir: &Path) -> Result<(), Am72Error> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the call.
    let ok = unsafe { windows_sys::Win32::System::LibraryLoader::SetDllDirectoryW(wide.as_ptr()) };
    if ok == 0 {
        return Err(Am72Error::error(Code::RuntimeUnavailable));
    }
    Ok(())
}

thread_local! {
    /// pdfium binds once per process and refuses a second bind with
    /// `PdfiumLibraryBindingsAlreadyInitialized`, so the binding is kept here
    /// and reused. A thread-local is enough: the window renders on one thread.
    static ENGINE: std::cell::RefCell<Option<(PathBuf, Pdfium)>> =
        const { std::cell::RefCell::new(None) };
}

/// Bind to the engine we just unpacked, or hand back the binding made earlier.
fn with_engine<T>(
    use_engine: impl FnOnce(&Pdfium) -> Result<T, Am72Error>,
) -> Result<T, Am72Error> {
    let dll = ensure_pdfium()?;
    ENGINE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.as_ref().is_none_or(|(bound, _)| bound != &dll) {
            let bindings = Pdfium::bind_to_library(&dll).map_err(|error| {
                Am72Error::error(Code::RuntimeUnavailable)
                    .with_detail(format!("bind {}: {error}", dll.display()))
            })?;
            *slot = Some((dll.clone(), Pdfium::new(bindings)));
        }
        match slot.as_ref() {
            Some((_, pdfium)) => use_engine(pdfium),
            None => Err(Am72Error::error(Code::RuntimeUnavailable)),
        }
    })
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
    with_engine(|pdfium| {
        let document = pdfium.load_pdf_from_byte_vec(pdf.to_vec(), None).map_err(|error| {
            Am72Error::error(Code::PackageDamaged).with_detail(format!("pdfium: {error}"))
        })?;
        let index =
            i32::try_from(page_index).map_err(|_| Am72Error::error(Code::PackageDamaged))?;
        let page =
            document.pages().get(index).map_err(|_| Am72Error::error(Code::PackageDamaged))?;

        let width = i32::try_from(target_width.max(320))
            .map_err(|_| Am72Error::error(Code::PackageDamaged))?;
        let config = PdfRenderConfig::new().set_target_width(width);
        let bitmap =
            page.render_with_config(&config).map_err(|_| Am72Error::error(Code::PackageDamaged))?;

        let width =
            u32::try_from(bitmap.width()).map_err(|_| Am72Error::error(Code::PackageDamaged))?;
        let height =
            u32::try_from(bitmap.height()).map_err(|_| Am72Error::error(Code::PackageDamaged))?;
        Ok(RenderedPage { width, height, rgba: bitmap.as_rgba_bytes().to_vec() })
    })
}

/// How many pages the document has.
pub fn page_count(pdf: &[u8]) -> Result<usize, Am72Error> {
    with_engine(|pdfium| {
        let document = pdfium.load_pdf_from_byte_vec(pdf.to_vec(), None).map_err(|error| {
            Am72Error::error(Code::PackageDamaged).with_detail(format!("pdfium: {error}"))
        })?;
        Ok(document.pages().len() as usize)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-page PDF with a black square in the middle, assembled by hand so
    /// the test needs no fixture file and nothing from the disk.
    fn tiny_pdf() -> Vec<u8> {
        let content = "0 0 0 rg 40 40 120 120 re f\n";
        let objects = [
            String::from("<</Type/Catalog/Pages 2 0 R>>"),
            String::from("<</Type/Pages/Kids[3 0 R]/Count 1>>"),
            String::from(
                "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]/Contents 4 0 R/Resources<<>>>>",
            ),
            format!("<</Length {}>>\nstream\n{}endstream", content.len(), content),
        ];

        let mut out = String::from("%PDF-1.4\n");
        let mut offsets = Vec::new();
        for (index, body) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.push_str(&format!("{} 0 obj\n{}\nendobj\n", index + 1, body));
        }
        let xref_at = out.len();
        out.push_str(&format!("xref\n0 {}\n", objects.len() + 1));
        out.push_str("0000000000 65535 f \n");
        for offset in &offsets {
            out.push_str(&format!("{offset:010} 00000 n \n"));
        }
        out.push_str(&format!(
            "trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{xref_at}\n%%EOF\n",
            objects.len() + 1
        ));
        out.into_bytes()
    }

    #[test]
    fn the_engine_unpacks_once_into_the_runtime_folder() -> Result<(), Box<dyn std::error::Error>> {
        let dll = ensure_pdfium()?;
        assert!(dll.starts_with(runtime_dir()), "unpacked outside the runtime folder: {dll:?}");
        let on_disk = std::fs::read(&dll)?;
        assert_eq!(sha256_hex(&on_disk), PDFIUM_SHA256);
        Ok(())
    }

    #[test]
    fn a_real_pdf_page_renders_from_memory() -> Result<(), Box<dyn std::error::Error>> {
        let pdf = tiny_pdf();
        let count = page_count(&pdf).map_err(|error| {
            format!("page_count failed: {:?} detail={:?}", error.code(), error.detail())
        })?;
        assert_eq!(count, 1);

        let page = render_page(&pdf, 0, 200).map_err(|error| {
            format!("render failed: {:?} detail={:?}", error.code(), error.detail())
        })?;
        assert!(page.width > 0 && page.height > 0);
        assert_eq!(page.rgba.len(), (page.width * page.height * 4) as usize);

        // The black square has to reach the pixels; a blank page would mean the
        // engine loaded but drew nothing.
        let dark = page.rgba.chunks(4).any(|p| p[0] < 64 && p[1] < 64 && p[2] < 64);
        assert!(dark, "the page came back without the black square drawn on it");
        Ok(())
    }
}
