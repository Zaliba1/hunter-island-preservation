// SPDX-License-Identifier: MPL-2.0
//! Date styles for the six game localizations. Weekdays start on Sunday.
//! The existing emulated clock uses 24-hour time independently of these labels.
pub(super) struct Symbols {
    pub styles: [&'static str; 5],
    pub short_months: [&'static str; 12],
    pub months: [&'static str; 12],
    pub short_days: [&'static str; 7],
    pub days: [&'static str; 7],
}

#[rustfmt::skip]
const EN: Symbols = Symbols {
    styles: ["", "M/d/yy", "MMM d, yyyy", "MMMM d, yyyy", "EEEE, MMMM d, yyyy"],
    short_months: ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    months: ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
    short_days: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    days: ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
};

#[rustfmt::skip]
const DE: Symbols = Symbols {
    styles: ["", "dd.MM.yy", "dd.MM.yyyy", "d. MMMM yyyy", "EEEE, d. MMMM yyyy"],
    short_months: ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez."],
    months: ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"],
    short_days: ["So.", "Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa."],
    days: ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"],
};

#[rustfmt::skip]
const FR: Symbols = Symbols {
    styles: ["", "dd/MM/yy", "d MMM yyyy", "d MMMM yyyy", "EEEE d MMMM yyyy"],
    short_months: ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."],
    months: ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"],
    short_days: ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."],
    days: ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"],
};

#[rustfmt::skip]
const IT: Symbols = Symbols {
    styles: ["", "dd/MM/yy", "d MMM yyyy", "d MMMM yyyy", "EEEE d MMMM yyyy"],
    short_months: ["gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic"],
    months: ["gennaio", "febbraio", "marzo", "aprile", "maggio", "giugno", "luglio", "agosto", "settembre", "ottobre", "novembre", "dicembre"],
    short_days: ["dom", "lun", "mar", "mer", "gio", "ven", "sab"],
    days: ["domenica", "lunedì", "martedì", "mercoledì", "giovedì", "venerdì", "sabato"],
};

#[rustfmt::skip]
const ES: Symbols = Symbols {
    styles: ["", "d/M/yy", "d MMM yyyy", "d 'de' MMMM 'de' yyyy", "EEEE, d 'de' MMMM 'de' yyyy"],
    short_months: ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"],
    months: ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"],
    short_days: ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"],
    days: ["domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado"],
};

#[rustfmt::skip]
const JA: Symbols = Symbols {
    styles: ["", "yyyy/MM/dd", "yyyy年M月d日", "yyyy年M月d日", "yyyy年M月d日EEEE"],
    short_months: ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
    months: ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
    short_days: ["日", "月", "火", "水", "木", "金", "土"],
    days: ["日曜日", "月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日"],
};

pub(super) fn for_language(code: &str) -> &'static Symbols {
    match code {
        "de" => &DE,
        "es" => &ES,
        "fr" => &FR,
        "it" => &IT,
        "ja" => &JA,
        _ => &EN,
    }
}
