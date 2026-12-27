//! Minimal C ABI used by the Echo language binding.

use carve::api::{self, Error, Includes, RenderOptions};
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::ptr;
use std::slice;

const STATUS_OK: i32 = 0;
const STATUS_INVALID_POINTER: i32 = 1;
const STATUS_INPUT_INVALID: i32 = 2;
const STATUS_PANIC: i32 = 3;
const STATUS_ENGINE_ERROR: i32 = 4;

/// Render Carve source bytes to UTF-8 HTML.
///
/// Returns zero on success, one for invalid pointers, two for source input
/// rejected by the engine, three for a Rust panic, and four for another engine
/// error. Malformed UTF-8 source bytes are replaced, as in Carve 0.2.
/// On success, the caller owns
/// `out_data` and must release it with [`carve_html_free`].
///
/// # Safety
///
/// `input` must address `input_len` readable bytes. `out_data` and `out_len`
/// must be valid writable pointers.
#[no_mangle]
pub unsafe extern "C" fn carve_to_html(
    input: *const u8,
    input_len: usize,
    out_data: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    render_into(input, input_len, out_data, out_len, || {
        Ok(RenderOptions::default())
    })
}

/// Render the source of the file at `path`, with its includes expanded.
///
/// Include paths resolve against the including file, and only files inside the
/// directory of `path` are read. An include that cannot be read stays as
/// written. The status codes and the ownership of `out_data` are those of
/// [`carve_to_html`]; a path that names no file is status two, and a
/// directory that cannot be read is status four.
///
/// # Safety
///
/// `input` must address `input_len` readable bytes and `path` must address
/// `path_len` readable bytes. `out_data` and `out_len` must be valid writable
/// pointers.
#[no_mangle]
pub unsafe extern "C" fn carve_to_html_with_includes(
    input: *const u8,
    input_len: usize,
    path: *const u8,
    path_len: usize,
    out_data: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    render_into(input, input_len, out_data, out_len, || {
        let path = input_bytes(path, path_len).ok_or(STATUS_INVALID_POINTER)?;
        let mut options = RenderOptions::default();
        options.includes = Some(includes_beside(&native_path(path)?)?);
        Ok(options)
    })
}

/// The includes of the file at `path`, confined to its directory.
fn includes_beside(path: &Path) -> Result<Includes, i32> {
    // Without this check an empty path would open the working directory, and
    // `file_name` alone reads `docs/` and `docs/.` as a file named `docs`.
    let text = path.as_os_str().as_encoded_bytes();
    let last = text
        .rsplit(|&byte| std::path::is_separator(byte.into()))
        .next();
    if path.file_name().is_none()
        || matches!(last, Some(b"" | b"."))
        || text.contains(&0)
        || path.is_dir()
    {
        return Err(STATUS_INPUT_INVALID);
    }
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let root = fs::canonicalize(parent).map_err(|_| STATUS_ENGINE_ERROR)?;
    let resolver = api::fs::resolver(&root).map_err(|_| STATUS_ENGINE_ERROR)?;
    let mut includes = Includes::new(resolver);
    includes.file = fs::canonicalize(path).ok().and_then(|file| {
        let id = file.strip_prefix(&root).ok()?;
        let parts: Vec<_> = id
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect();
        Some(parts.join("/"))
    });
    Ok(includes)
}

#[cfg(unix)]
fn native_path(bytes: &[u8]) -> Result<PathBuf, i32> {
    use std::os::unix::ffi::OsStrExt;
    Ok(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)))
}

#[cfg(not(unix))]
fn native_path(bytes: &[u8]) -> Result<PathBuf, i32> {
    std::str::from_utf8(bytes)
        .map(PathBuf::from)
        .map_err(|_| STATUS_INPUT_INVALID)
}

unsafe fn input_bytes<'a>(data: *const u8, len: usize) -> Option<&'a [u8]> {
    match (data.is_null(), len) {
        (_, 0) => Some(&[]),
        (true, _) => None,
        (false, _) => Some(slice::from_raw_parts(data, len)),
    }
}

unsafe fn render_into(
    input: *const u8,
    input_len: usize,
    out_data: *mut *mut u8,
    out_len: *mut usize,
    options: impl FnOnce() -> Result<RenderOptions, i32>,
) -> i32 {
    if out_data.is_null() || out_len.is_null() {
        return STATUS_INVALID_POINTER;
    }

    ptr::write(out_data, ptr::null_mut());
    ptr::write(out_len, 0);

    let Some(bytes) = input_bytes(input, input_len) else {
        return STATUS_INVALID_POINTER;
    };
    match catch_unwind(AssertUnwindSafe(|| {
        options().map(|options| api::render(bytes, &options))
    })) {
        Ok(Ok(Ok(html))) if html.is_empty() => STATUS_OK,
        Ok(Ok(Ok(html))) => {
            let mut bytes = html.into_bytes().into_boxed_slice();
            ptr::write(out_data, bytes.as_mut_ptr());
            ptr::write(out_len, bytes.len());
            std::mem::forget(bytes);
            STATUS_OK
        }
        Ok(Ok(Err(Error::Input { .. }))) => STATUS_INPUT_INVALID,
        Ok(Ok(Err(_))) => STATUS_ENGINE_ERROR,
        Ok(Err(status)) => status,
        Err(_) => STATUS_PANIC,
    }
}

/// Release a buffer returned by [`carve_to_html`] or
/// [`carve_to_html_with_includes`].
///
/// # Safety
///
/// The pointer and length must be an unchanged pair returned by one of these
/// functions, and the pair must be freed at most once.
#[no_mangle]
pub unsafe extern "C" fn carve_html_free(data: *mut u8, len: usize) {
    if data.is_null() {
        return;
    }
    drop(Box::from_raw(ptr::slice_from_raw_parts_mut(data, len)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_and_releases_html() {
        let source = b"# Hello\n\n/italic/ and *bold*.";
        let mut data = ptr::null_mut();
        let mut len = 0;
        let status = unsafe { carve_to_html(source.as_ptr(), source.len(), &mut data, &mut len) };
        assert_eq!(status, STATUS_OK);
        let html = unsafe { std::str::from_utf8(slice::from_raw_parts(data, len)).unwrap() };
        assert_eq!(html, "<section id=\"Hello\">\n  <h1>Hello</h1>\n  <p><em>italic</em> and <strong>bold</strong>.</p>\n</section>");
        unsafe { carve_html_free(data, len) };
    }

    #[test]
    fn replaces_invalid_utf8_and_releases_html() {
        let source = [0xff];
        let mut data = ptr::null_mut();
        let mut len = 0;
        let status = unsafe { carve_to_html(source.as_ptr(), source.len(), &mut data, &mut len) };
        assert_eq!(status, STATUS_OK);
        let html = unsafe { std::str::from_utf8(slice::from_raw_parts(data, len)).unwrap() };
        assert_eq!(html, "<p>�</p>");
        unsafe { carve_html_free(data, len) };
    }

    #[test]
    fn uses_secure_html_defaults() {
        let source = b"```=html\n<script>alert(1)</script>\n```";
        let mut data = ptr::null_mut();
        let mut len = 0;
        let status = unsafe { carve_to_html(source.as_ptr(), source.len(), &mut data, &mut len) };
        assert_eq!(status, STATUS_OK);
        let html = unsafe { std::str::from_utf8(slice::from_raw_parts(data, len)).unwrap() };
        assert!(!html.contains("<script>"));
        assert!(html.contains("&lt;script&gt;"));
        unsafe { carve_html_free(data, len) };
    }

    #[test]
    fn denies_unsafe_link_schemes() {
        let source = b"[link](javascript:alert(1))";
        let mut data = ptr::null_mut();
        let mut len = 0;
        let status = unsafe { carve_to_html(source.as_ptr(), source.len(), &mut data, &mut len) };
        assert_eq!(status, STATUS_OK);
        let html = unsafe { std::str::from_utf8(slice::from_raw_parts(data, len)).unwrap() };
        assert!(!html.contains("href=\"javascript:"));
        unsafe { carve_html_free(data, len) };
    }

    #[test]
    fn rejects_a_null_nonempty_input_without_allocating() {
        let mut data = ptr::NonNull::<u8>::dangling().as_ptr();
        let mut len = 99;
        let status = unsafe { carve_to_html(ptr::null(), 1, &mut data, &mut len) };
        assert_eq!(status, STATUS_INVALID_POINTER);
        assert!(data.is_null());
        assert_eq!(len, 0);
    }

    #[test]
    fn accepts_an_empty_input() {
        let mut data = ptr::NonNull::<u8>::dangling().as_ptr();
        let mut len = 99;
        let status = unsafe { carve_to_html(ptr::null(), 0, &mut data, &mut len) };
        assert_eq!(status, STATUS_OK);
        assert!(data.is_null());
        assert_eq!(len, 0);
    }

    fn render_file(path: &Path) -> (i32, String) {
        let source = fs::read(path).unwrap();
        let name = path.to_str().unwrap();
        let mut data = ptr::null_mut();
        let mut len = 0;
        let status = unsafe {
            carve_to_html_with_includes(
                source.as_ptr(),
                source.len(),
                name.as_ptr(),
                name.len(),
                &mut data,
                &mut len,
            )
        };
        let html = unsafe { input_bytes(data, len) }.unwrap().to_vec();
        unsafe { carve_html_free(data, len) };
        (status, String::from_utf8(html).unwrap())
    }

    fn include_fixture(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("echo-carve-{name}-{}", std::process::id()));
        fs::create_dir_all(dir.join("docs/parts")).unwrap();
        fs::write(dir.join("outside.crv"), "secret\n").unwrap();
        fs::write(dir.join("docs/plain.crv"), "x 中 é\n").unwrap();
        fs::write(dir.join("docs/parts/a.crv"), "{{ b.crv }}\n").unwrap();
        fs::write(dir.join("docs/parts/b.crv"), "nested\n").unwrap();
        dir
    }

    #[test]
    fn expands_includes_relative_to_the_including_file() {
        let dir = include_fixture("expand");
        let entry = dir.join("docs/entry.crv");
        fs::write(&entry, "{{ plain.crv }}\n\n{{ parts/a.crv }}\n").unwrap();
        let (status, html) = render_file(&entry);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(status, STATUS_OK);
        assert_eq!(html, "<p>x 中 é</p>\n<p>nested</p>");
    }

    #[test]
    fn leaves_unreadable_outside_and_cyclic_includes_as_written() {
        let dir = include_fixture("refuse");
        let entry = dir.join("docs/entry.crv");
        let source = "{{ missing.crv }}\n\n{{ ../outside.crv }}\n\n{{ entry.crv }}\n";
        fs::write(&entry, source).unwrap();
        let (status, html) = render_file(&entry);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(status, STATUS_OK);
        assert_eq!(
            html,
            "<p>{{ missing.crv }}</p>\n<p>{{ ../outside.crv }}</p>\n<p>{{ entry.crv }}</p>"
        );
    }

    #[test]
    fn rejects_paths_that_name_no_file() {
        for path in ["", "..", "docs/", "docs/.", "src", "a\0b.crv"] {
            let mut data = ptr::null_mut();
            let mut len = 0;
            let status = unsafe {
                carve_to_html_with_includes(
                    ptr::null(),
                    0,
                    path.as_ptr(),
                    path.len(),
                    &mut data,
                    &mut len,
                )
            };
            assert_eq!(status, STATUS_INPUT_INVALID, "{path:?}");
            assert!(data.is_null());
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_backslash_in_a_file_name_is_not_a_separator() {
        let dir = include_fixture("backslash");
        let entry = dir.join("docs/one\\entry.crv");
        fs::write(&entry, "{{ plain.crv }}\n").unwrap();
        let (status, html) = render_file(&entry);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!((status, html.as_str()), (STATUS_OK, "<p>x 中 é</p>"));
    }

    #[test]
    fn does_not_expand_includes_without_a_path() {
        let source = b"{{ lib.rs }}";
        let mut data = ptr::null_mut();
        let mut len = 0;
        let status = unsafe { carve_to_html(source.as_ptr(), source.len(), &mut data, &mut len) };
        assert_eq!(status, STATUS_OK);
        let html = unsafe { std::str::from_utf8(slice::from_raw_parts(data, len)).unwrap() };
        assert_eq!(html, "<p>{{ lib.rs }}</p>");
        unsafe { carve_html_free(data, len) };
    }

    #[test]
    fn rejects_a_null_nonempty_path() {
        let mut data = ptr::null_mut();
        let mut len = 0;
        let status = unsafe {
            carve_to_html_with_includes(ptr::null(), 0, ptr::null(), 1, &mut data, &mut len)
        };
        assert_eq!(status, STATUS_INVALID_POINTER);
        assert!(data.is_null());
    }
}
