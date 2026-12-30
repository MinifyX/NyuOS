// SPDX-License-Identifier: GPL-2.0-or-later
//! `wldap32`: Verzeichnisse über LDAP. Verbinden können wir uns noch mit keinem, deshalb gibt es auch nie eine Antwort zu lesen.
//! Programme mit eingebautem curl verlangen die Funktionen trotzdem schon beim Start, meist über ihre Nummer, siehe `numbers.rs`.
use nt::Word;

const NOT_SUPPORTED: u32 = 92; // LDAP_NOT_SUPPORTED

macro_rules! refuse {
    ($($result:ty = $value:expr => $($name:ident($($more:ident)*))*;)*) => { $($(
        #[bridge::export]
        pub extern "C" fn $name($($more: Word),*) -> $result {
            $(let _ = $more;)*
            $value
        }
    )*)* };
}
refuse! {
    u32 = NOT_SUPPORTED => ldap_set_option(a b c) ldap_simple_bind_s(a b c) ldap_bind_s(a b c d) ldap_unbind_s(a) ldap_search_s(a b c d e f g);
    // Kein Zeiger: keine Verbindung, kein Eintrag, kein Text
    Word = 0 => ldap_sslinit(a b c) ldap_first_entry(a b) ldap_next_entry(a b) ldap_first_attribute(a b c) ldap_next_attribute(a b c) ldap_get_dn(a b)
        ldap_get_values_len(a b c);
    // Freizugeben gibt es nichts.
    u32 = 0 => ldap_msgfree(a) ldap_value_free_len(a);
    () = () => ldap_memfree(a) ber_free(a b);
}
#[bridge::export]
pub extern "C" fn ldap_err2string(error: u32) -> *const u8 {
    match error {
        0 => c"Success",
        NOT_SUPPORTED => c"Not Supported",
        _ => c"",
    }.as_ptr().cast()
}
