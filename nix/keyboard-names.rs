/// Iliada: a keyboard layout's name in the session's language ("Greek" is
/// "Ελληνικά"), from the translations that come with the layouts. Added to
/// COSMIC's sign-in screen and top bar by nix/modules/desktop.nix, which puts
/// their folder in; `gettext` is in the C library.
fn iliada_keyboard_name(name: &str) -> String {
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    unsafe extern "C" {
        fn newlocale(categories: c_int, locale: *const c_char, base: *mut c_void) -> *mut c_void;
        fn uselocale(locale: *mut c_void) -> *mut c_void;
        fn bindtextdomain(domain: *const c_char, folder: *const c_char) -> *mut c_char;
        fn bind_textdomain_codeset(domain: *const c_char, codeset: *const c_char) -> *mut c_char;
        fn dgettext(domain: *const c_char, text: *const c_char) -> *mut c_char;
    }
    const LC_MESSAGES_MASK: c_int = 1 << 5;
    const DOMAIN: *const c_char = c"xkeyboard-config".as_ptr();
    static LANGUAGE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let Ok(text) = CString::new(name) else { return name.to_owned() };
    // SAFETY: every pointer is to a C string that outlives its call, dgettext
    // answers with one of the library's own or with `text`, and the locale is
    // made once and never freed.
    unsafe {
        let language = *LANGUAGE.get_or_init(|| {
            bindtextdomain(DOMAIN, c"@translations@".as_ptr());
            bind_textdomain_codeset(DOMAIN, c"UTF-8".as_ptr());
            newlocale(LC_MESSAGES_MASK, c"".as_ptr(), std::ptr::null_mut()) as usize
        });
        if language == 0 {
            return name.to_owned();
        }
        // For this thread and this question only. With the whole program in
        // Greek, the lock screen asked for the "Kodikos prosvasis:".
        let before = uselocale(language as *mut c_void);
        let found = CStr::from_ptr(dgettext(DOMAIN, text.as_ptr())).to_string_lossy().into_owned();
        uselocale(before);
        found
    }
}

#[cfg(test)]
mod iliada_keyboard_name_tests {
    #[test]
    fn the_rest_of_the_program_keeps_its_language() {
        use std::ffi::{CStr, c_char, c_int};
        unsafe extern "C" {
            fn setlocale(category: c_int, locale: *const c_char) -> *mut c_char;
        }
        // SAFETY: the answer is a C string of the library's own.
        let now = || unsafe { CStr::from_ptr(setlocale(5, std::ptr::null())).to_owned() };
        // SAFETY: nothing else here reads it. This one comes with every C library.
        unsafe { std::env::set_var("LC_ALL", "C.UTF-8") };
        let before = now();
        assert_eq!(super::iliada_keyboard_name("no such layout"), "no such layout");
        assert_eq!(now(), before);
    }
}
