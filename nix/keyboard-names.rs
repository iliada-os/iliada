
/// Iliada: a keyboard layout's name in the session's language ("Greek" is
/// "Ελληνικά"), from the translations that come with the layouts. Added to
/// COSMIC's sign-in screen and top bar by nix/modules/desktop.nix, which puts
/// their folder in; `gettext` is in the C library.
fn iliada_keyboard_name(name: &str) -> String {
    use std::ffi::{CStr, CString, c_char, c_int};
    unsafe extern "C" {
        fn setlocale(category: c_int, locale: *const c_char) -> *mut c_char;
        fn bindtextdomain(domain: *const c_char, folder: *const c_char) -> *mut c_char;
        fn bind_textdomain_codeset(domain: *const c_char, codeset: *const c_char) -> *mut c_char;
        fn dgettext(domain: *const c_char, text: *const c_char) -> *mut c_char;
    }
    const LC_MESSAGES: c_int = 5;
    const DOMAIN: *const c_char = c"xkeyboard-config".as_ptr();
    static READY: std::sync::Once = std::sync::Once::new();
    let Ok(text) = CString::new(name) else { return name.to_owned() };
    // SAFETY: every pointer is to a C string that outlives its call, and
    // dgettext answers with one of the library's own, or with `text`.
    unsafe {
        READY.call_once(|| {
            setlocale(LC_MESSAGES, c"".as_ptr());
            bindtextdomain(DOMAIN, c"@translations@".as_ptr());
            bind_textdomain_codeset(DOMAIN, c"UTF-8".as_ptr());
        });
        CStr::from_ptr(dgettext(DOMAIN, text.as_ptr())).to_string_lossy().into_owned()
    }
}
