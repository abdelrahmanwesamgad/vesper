//! Which steps the user is asked about first.
use crate::{action::Action, os::{Focus, Front}};
use regex::Regex;
use std::sync::OnceLock;

pub const TERMINALS: &[&str] = &[
    "terminal",
    "windows terminal",
    "wt",
    "powershell",
    "pwsh",
    "command prompt",
    "cmd",
    "conhost",
    "wsl",
    "git bash",
    "bash",
    "mintty",
    "konsole",
    "gnome-terminal",
    "ptyxis",
    "console",
    "kgx",
    "xterm",
    "uxterm",
    "urxvt",
    "tilix",
    "alacritty",
    "kitty",
    "wezterm",
    "ghostty",
    "xfce terminal",
    "xfce4-terminal",
    "terminator",
    "foot",
    "rio",
    "warp",
    "hyper",
    "tabby",
    "iterm",
    "iterm2",
    "mate-terminal",
    "lxterminal",
    "qterminal",
    "sakura",
    "yakuake",
    "guake",
];

pub const BROWSERS: &[&str] = &[
    "chrome",
    "firefox",
    "edge",
    "brave",
    "opera",
    "vivaldi",
    "chromium",
    "arc",
    "safari",
    "orion",
    "zen",
    "floorp",
    "librewolf",
    "waterfox",
    "tor browser",
    "epiphany",
    "falkon",
    "midori",
];

const RISKY_ADMIN_APPS: &[&str] = &[
    "regedit",
    "registry editor",
    "services",
    "task manager",
    "taskmgr",
    "group policy",
    "disk management",
    "diskmgmt",
    "gparted",
    "software updater",
    "software updates",
    "update manager",
    "software & updates",
    "windows update",
    "mintupdate",
    "pamac",
    "dnfdragora",
    "synaptic",
    "mmc",
    "microsoft management console",
];

const FILE_MANAGERS: &[&str] = &[
    "file explorer",
    "files",
    "nautilus",
    "dolphin",
    "thunar",
    "nemo",
    "caja",
    "pcmanfm",
    "pcmanfm-qt",
    "konqueror",
    "krusader",
    "double commander",
    "total commander",
    "finder",
];

const LAUNCHERS: &[&str] = &[
    "powertoys run",
    "command palette",
    "flow launcher",
    "krunner",
    "rofi",
    "wofi",
    "ulauncher",
    "albert",
    "dmenu",
    "fuzzel",
    "walker",
    "raycast",
    "alfred",
    "launchbar",
    "spotlight",
];

/// Windows' names of the harmless pages in the other languages of the menus, from its language packs. A name that is missing is asked about.
#[rustfmt::skip]
const PLAIN_SETTINGS_ABROAD: &[&str] = &[
    "bluetooth والأجهزة", "إضفاء طابع شخصي", "إمكانية الوصول", "الألعاب", "الألوان", "الإعلامات", "التاريخ والوقت", "التركيز", "الخلفية", "الشبكة والإنترنت", "الصوت", "الطابعات والماسحات الضوئية", "الطاقة والبطارية", "اللغة والوقت", "الماوس", "النظام", "جهاز العرض", "حول", "خطوط", "شريط المهام", "صوت", "عام", "لوحة المفاتيح", "لوحة لمس", "لوحة مفاتيح", "مساحة التخزين", "معالجة متعددة", // Arabic
    "allgemein", "barrierefreiheit", "benachrichtigungen", "bildschirm", "bluetooth und geräte", "datum und zeit", "drucker und scanner", "farben", "fokus", "hintergrund", "info", "maus", "netzwerk und internet", "personalisierung", "schriftarten", "speicher", "spielen", "strom und akku", "taskleiste", "tastatur", "wlan", "zeit und sprache", // German
    "accesibilidad", "almacenamiento", "barra de tareas", "bluetooth y dispositivos", "colores", "concentración", "energía y batería", "fecha y hora", "fondo", "fuentes", "hora e idioma", "impresoras y escáneres", "información", "juegos", "multitarea", "notificaciones", "panel táctil", "pantalla", "personalización", "red e internet", "sistema", "sonido", "teclado", // Spanish
    "accessibilité", "arrière-plan", "barre des tâches", "batterie et alimentation", "bluetooth et appareils", "clavier", "concentration", "couleurs", "date et heure", "général", "heure et langue", "imprimantes et scanners", "informations système", "jeux", "multitâche", "pavé tactile", "personnalisation", "polices", "réseau et internet", "son", "souris", "stockage", "système", "écran", // French
    "accessibilità", "alimentazione e batteria", "archiviazione", "barra delle applicazioni", "bluetooth e dispositivi", "caratteri", "colori", "concentrazione", "data e ora", "data/ora e lingua", "generale", "giochi", "informazioni sul sistema", "notifiche", "personalizzazione", "rete e internet", "schermo", "sfondo", "stampanti e scanner", "tastiera", // Italian
    "aan/uit en accu", "achtergrond", "algemeen", "beeldscherm", "bluetooth en apparaten", "datum en tijd", "geluid", "kleuren", "lettertypen", "meldingen", "muis", "netwerk en internet", "opslag", "persoonlijke instellingen", "printers en scanners", "systeem", "taakbalk", "tijd en taal", "toegankelijkheid", "toetsenbord", // Dutch
    "bluetooth i urządzenia", "czas i język", "czcionki", "data i godzina", "drukarki i skanery", "dźwięk", "granie", "informacje", "klawiatura", "kolory", "mysz", "obsługa wielu zadań", "ogólne", "pamięć", "pasek zadań", "personalizacja", "powiadomienia", "płytka dotykowa", "sieć i internet", "tło", "ułatwienia dostępu", "wyświetlacz", "zasilanie i bateria", // Polish
    "acessibilidade", "armazenamento", "barra de tarefas", "bluetooth e dispositivos", "cores", "data e hora", "energia e bateria", "foco", "fontes", "geral", "impressoras e scanners", "jogos", "multitarefas", "notificações", "personalização", "rede e internet", "sobre", "som", "tela", "tela de fundo", "áudio", // Portuguese (BR)
    "acerca de", "concentração", "ecrã", "fundo", "rato", "tipos de letra", // Portuguese (PT)
    "bluetooth и устройства", "время и язык", "дата и время", "дисплей", "звук", "игры", "клавиатура", "многозадачность", "мышь", "о системе", "общие", "память", "панель задач", "персонализация", "питание и батарея", "принтеры и сканеры", "сенсорная панель", "сеть и интернет", "система", "специальные возможности", "уведомления", "фокусировка", "фон", "цвета", "шрифты", // Russian
    "arka plan", "ağ ve internet", "bildirimler", "bluetooth ve cihazlar", "depolama", "dokunmatik yüzey", "ekran", "erişilebilirlik", "fare", "genel", "görev çubuğu", "güç ve pil", "kişiselleştirme", "klavye", "odaklanma", "oyun", "renkler", "ses", "sistem", "sistem bilgisi", "tarih ve saat", "yazı tipleri", "yazıcılar ve tarayıcılar", "zaman ve dil", "çok görevli", // Turkish
    "bluetooth та пристрої", "акумулятор і живлення", "аудіо", "багатозадачність", "дата й час", "загальні", "зосередження", "клавіатура", "кольори", "мережа та інтернет", "миша", "панель завдань", "персоналізація", "принтери та сканери", "про систему", "сенсорна панель", "спеціальні можливості", "сповіщення", "сховище", "час і мова", "шрифти", "ігри", // Ukrainian
    // and what GNOME 46 and 50 call theirs, from their own translations
    "الإتاحة", "المظهر", "بلوتوث", "اللون", "الشاشات", "الفأرة و لوحة اللمس", "تعدد المهام", "الشبكة", "التنبيهات", "الطاقة", "الطابعات", "واي فاي", // Arabic
    "barrierefreiheit", "darstellung", "farbe", "farbverwaltung", "anzeigegeräte", "maus und tastfeld", "netzwerk", "energie", "drucker", "klang", "wlan", // German
    "accesibilidad", "apariencia", "fondo de escritorio", "gestión de color", "monitores", "ratón y panel táctil", "multitarea", "red", "energía", "impresoras", "inalámbrica", // Spanish
    "accessibilité", "apparence", "couleur", "gestion des couleurs", "écrans", "souris et pavé tactile", "multi-tâches", "réseau", "énergie", "imprimantes", // French
    "accessibilità", "aspetto", "colore", "gestione colori", "schermi", "mouse e touchpad", "multi-attività", "rete", "energia", "stampanti", // Italian
    "toegankelijkheid", "weergave", "kleur", "kleurbeheer", "schermen", "muis en touchpad", "multitasken", "netwerk", "notificaties", // Dutch
    "ułatwienia dostępu", "wygląd", "kolor", "zarządzanie kolorami", "ekrany", "mysz i panel dotykowy", "wielozadaniowość", "sieć", "zasilanie", "drukarki", // Polish
    "acessibilidade", "aparência", "fundo do ecrã", "cor", "gestão de cor", "ecrãs", "rato e painel tátil", "multitarefa", "rede", "impressoras", // Portuguese
    "plano de fundo", "gerenciamento de cor", "multitarefas", // Brazil
    "специальные возможности", "внешний вид", "цвет", "управление цветом", "настройка экранов", "мышь и сенсорная панель", "многозадачность", "сеть", "питание", "принтеры", // Russian
    "erişilebilirlik", "görünüm", "renk", "renk yönetimi", "ekranlar", "fare ve dokunmatik yüzey", "çoklu görev", "ağ", "güç", "yazıcılar", "kablosuz", // Turkish
    "доступність", "вигляд", "колір", "керування кольорами", "дисплеї", "миша та сенсорний пристрій", "багатозадачність", "мережа", "живлення", "принтери", // Ukrainian
];

/// Settings pages that cannot grant permissions, change accounts/security, reset or install updates.
/// Not "Settings": GNOME calls the window so on every page, the one with the users too.
const PLAIN_SETTINGS: &[&str] = &[
    "appearance",
    "display",
    "displays",
    "sound",
    "audio",
    "wallpaper",
    "background",
    "personalization",
    "screen saver",
    "taskbar",
    "dock",
    "desktop & dock",
    "keyboard",
    "mouse",
    "touchpad",
    "trackpad",
    "mouse & touchpad",
    "notifications",
    "wi-fi",
    "wi\u{2011}fi",
    "wifi",
    "network",
    "network & internet",
    "bluetooth",
    "bluetooth & devices",
    "battery",
    "power",
    "power & battery",
    "general",
    "system",
    "about",
    "focus",
    "multitasking",
    "accessibility",
    "time & language",
    "date & time",
    "gaming",
    "storage",
    "printers",
    "printers & scanners",
    "color",
    "colors",
    "color management",
    // KDE
    "display configuration",
    "night light",
    "night color",
    "energy saving",
    "power management",
    "global theme",
    "plasma style",
    "window decorations",
    "fonts",
    "icons",
    "cursors",
    "splash screen",
    "sound theme",
    "system sounds",
    "animations",
    "virtual desktops",
    "desktop effects",
    "screen edges",
    "window behavior",
    "task switcher",
];

const GUARDED_SETTINGS_WORDS: &[&str] = &[
    "privacy",
    "account",
    "user",
    "security",
    "reset",
    "recovery",
    "update",
    "permission",
    "camera",
    "microphone",
    "location",
    "firewall",
    "defender",
    "encryption",
    "bitlocker",
    "password",
    "credential",
    "sign-in",
    "passkey",
    "backup",
];

const CTRL: u8 = 1;
const SHIFT: u8 = 2;
const ALT: u8 = 4;
const SUPER: u8 = 8;

fn risky_label_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(send|delete|remove|pay|buy|purchase|order|post|publish|submit|transfer|trash|discard|erase|empty|reset|uninstall|checkout|check out|payment|confirm|authorize|approve|allow|log out|sign out|subscribe|unsubscribe|replace|overwrite|format|comment|don['’]t save|reply|donate|reserve|bid|merge|wipe|withdraw|move to bin|run|execute)s?\b|أرسل|\bاشتري?\b|اطلب|ادفع|مسح|استبدال|إرسال|ارسال|حذف|دفع|شراء|نشر|إزالة|تأكيد|سماح|إفراغ|تفريغ|إعادة تعيين|تسجيل الخروج|إلغاء التثبيت|إلغاء تثبيت ال(تطبيق|برنامج|إضاف)|إعادة ضبط|إعادة تحديد كلمة|تنفيذ|تحويل|تبرع|\b(?:ال)?اشتراك\b|\bالرد\b|سلة المهملات",
        )
        .unwrap()
    })
}

/// The same in German, French, Spanish, Portuguese, Italian, Russian and Turkish, as buttons say it.
fn risky_abroad_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let pattern = [
            r"senden|absenden|versenden|abschicken|löschen|entfernen|(jetzt )?kaufen|bezahlen|zahlen|zahlungspflichtig|bestellen|veröffentlichen|posten|überweisen|papierkorb|leeren|verwerfen|zurücksetzen|abmelden|kündigen|bestätigen|erlauben|zulassen|ersetzen|überschreiben|antworten|spenden|abonnieren|deinstallieren|ausführen|abo (beenden|kündigen)|beantworten|verschenken",
            r"envoyer|supprimer|effacer|retirer|acheter|payer|commander|publier|virer|corbeille|vider|réinitialiser|(se )?déconnecter|résilier|confirmer|autoriser|remplacer|écraser|répondre|s['’]abonner|se désabonner|désinstaller|exécuter|valider|exclure|déconnexion",
            r"enviar|eliminar|borrar|quitar|comprar|pagar|pedir|publicar|transferir|papelera|vaciar|descartar|restablecer|cerrar sesión|confirmar|autorizar|permitir|reemplazar|sobrescribir|responder|donar|suscribirse|desinstalar|ejecutar|(anular|cancelar) (la |mi )?suscripción|suscríbete|suprimir",
            r"excluir|apagar|remover|encomendar|lixeira|lixo|esvaziar|redefinir|sair da conta|terminar sessão|substituir|doar|assinar|executar|cancelar (a |minha )?assinatura|sobrescrever|assine|sair de todas as contas",
            r"invia|inviare|elimina|eliminare|cancella|rimuovi|acquista|compra|paga|ordina|pubblica|trasferisci|cestino|svuota|scarta|ripristina|esci dall['’]account|conferma|autorizza|consenti|sostituisci|sovrascrivi|rispondi|dona|abbonati|iscriviti|disinstalla|esegui|(annulla|disdici) (l['’])?(iscrizione|abbonamento)|reimposta|inizializza|rimuovere|esci da tutti gli account|confermare",
            r"отправить|послать|удалить|стереть|очистить|убрать|оплатить|оплата|заплатить|купить|заказать|оформить заказ|опубликовать|разместить|перевести|корзин[ауы]|сбросить|выйти|подтвердить|разрешить|одобрить|подписаться|отписаться|заменить|перезаписать|ответить|пожертвовать|забронировать|не сохранять|форматировать|выполнить|запустить|сброс|исключить из|стирать|удалять|удалите|удаление|отправьте|отправка|подтвердите|подтверждение|разрешите|разрешать|очистка|закрыть доступ|отменить разрешение",
            r"gönder|yolla|s[iİ]l|kaldır|temizle|öde|ödeme yap|satın al|s[iİ]pariş ver|yayınla|paylaş|para aktar|havale et|çöp kutusu(na taşı)?|çöpe at|boşalt|sıfırla|oturumu kapat|çıkış yap|onayla|[iİ]z[iİ]n ver|abone ol|abonel[iİ]kten çık|değ[iİ]şt[iİ]r|üzer[iİ]ne yaz|yanıtla|bağış yap|rezerve et|kaydetme|b[iİ]ç[iİ]mlend[iİ]r|çalıştır|yürüt|gönderin|satın alın|sıfırlayın|abone olun|aboneliği (bitir|iptal et)|doğrula|yayımla|s[iİ]l[iİ]n|kaldırın|tem[iİ]zley[iİ]n|ödey[iİ]n|onaylayın|doğrulayın|[iİ]z[iİ]n ver[iİ]n|yayınlayın|yayımlayın|paylaşın|yanıtlayın|değ[iİ]şt[iİ]r[iİ]n|boşaltın|çalıştırın|s[iİ]par[iİ]ş ver[iİ]n|çıkış yapın|oturum(u|unu|unuzu|ları|larını) kapat(ın)?|y[iİ]ne de aktar",
            r"verzend(en)?|verstuur|versturen|stuur|doorsturen|stuur door|vernietig(en)?|abonnement annuleren|indienen|dien in|plaats(en)?|posten|publiceer|publiceren|betaal|betalen|betaling|afrekenen|reken af|koop|kopen|aankoop|aankopen|bestel(len)?|bestelling|overmaken|maak over|overboeken|boek over|stort(en)?|verwijder(en)?|prullenmand|prullenbak|weggooien|gooi weg|wis(sen)?|leegmaken|maak leeg|legen|verwerp(en)?|reset(ten)?|opnieuw instellen|stel opnieuw in|terugzetten|zet terug|fabrieksinstellingen|de[iï]nstalleer|de[iï]nstalleren|uitloggen|log uit|afmelden|meld af|opzeggen|zeg op|uitschrijven|schrijf uit|bevestig(en)?|goedkeur(en)?|keur goed|toestaan|sta toe|autoriseer|autoriseren|machtig(en)?|vervang(en)?|overschrijf|overschrijven|beantwoord(en)?|antwoord(en)?|reageer|reageren|doneer|doneren|donatie|abonneer|abonneren|inschrijven|schrijf in|uitvoeren|voer uit|formatteer|formatteren|boeken|boek nu|reserveer|reserveren|niet opslaan|sla niet op|niet bewaren|bewaar niet|samenvoegen|voeg samen|bieden|bied|intrekken|trek in|stel .+ opnieuw in|meld (je|me) af|zeg (je |het )?abonnement op|antw|sturen|toch overzetten",
            r"wyślij|wysłać|wysyłaj|wysyłać|prześlij|przesłać|przesyłaj|przesyłać|przekaż|przekazać|przekazuj|przekazywać|(o)?publikuj|(o)?publikować|zamieść|zamieścić|zamieszczaj|zamieszczać|(za|o)płać|(za|o)płacić|płać|płacić|opłacaj|opłacać|płacę|do płatności|do kasy|kup|kupić|kupuj|kupować|kupuję|zamów|zamówić|zamawiaj|zamawiać|zamawiam|przelej|przelać|przelewaj|przelewać|(wykonaj|zleć) przelew|usuń|usunąć|usuwaj|usuwać|(s)?kasuj|(s)?kasować|wymaż|wymazać|wymazuj|wymazywać|(wy)?czyść|(wy)?czyścić|opróżnij|opróżnić|opróżniaj|opróżniać|kosz(a|u)?|odrzuć|odrzucić|odrzucaj|odrzucać|porzuć|porzucić|(z)?resetuj|(z)?resetować|przywróć ustawienia fabryczne|odinstaluj|odinstalować|odinstalowuj|odinstalowywać|wyloguj( się)?|wylogować( się)?|wylogowuj( się)?|(anuluj|anulować|zakończ|zakończyć) (subskrypcję|prenumeratę|członkostwo)|(zrezygnuj|zrezygnować) z (subskrypcji|prenumeraty|członkostwa)|potwierdź|potwierdzić|potwierdzaj|potwierdzać|potwierdzam|zatwierdź|zatwierdzić|zatwierdzaj|zatwierdzać|zezwól|zezwolić|zezwalaj|zezwalać|pozwól|pozwolić|pozwalaj|pozwalać|autoryzuj|autoryzować|zastąp|zastąpić|zastępuj|zastępować|zamień|zamienić|nadpisz|nadpisać|nadpisuj|nadpisywać|odpowiedz|odpowiedzieć|odpowiadaj|odpowiadać|wpłać|wpłacić|wesprzyj|(za)?subskrybuj|(za)?subskrybować|(za)?prenumeruj|uruchom|uruchomić|uruchamiaj|uruchamiać|wykonaj|wykonać|(s)?formatuj|(s)?formatować|(za)?rezerwuj|(za)?rezerwować|licytuj|zalicytuj|scal|scalić|nie zapisuj|nie zapisywać|nie zachowuj|nie zachowywać|złóż zamówienie|s?finalizuj|wykup|wykupić|doładuj|doładować|wypłać|wypłacić|skomentuj|dodaj komentarz|zgłoś|zgłosić|nadaj|nadać|odpisz|wyrzuć|wyrzucić|zniszcz|zniszczyć|wyzeruj|wyzerować|zamknij konto|zlikwiduj|unieważnij|dezaktywuj|przyjmij|usuwanie|resetowanie|(anuluj|cofnij) dostęp",
            r"надіслати|надішліть|надішли|надсилати|надсилайте|відправити|відправте|відправ|відправляти|переслати|перешліть|опублікувати|опублікуйте|публікувати|запостити|розмістити|поділитися|поділитись|оплатити|оплатіть|сплатити|сплатіть|заплатити|заплатіть|платити|оплата|купити|купіть|купуйте|купувати|придбати|придбайте|замовити|замовте|замовляти|оформити замовлення|оформіть замовлення|перевести|переведіть|переказати|перекажіть|переказ|видалити|видаліть|видали|видаляти|видаляйте|видалення|вилучити|вилучіть|вилучати|прибрати|приберіть|стерти|зітріть|стирати|очистити|очистіть|очищати|спорожнити|спорожніть|кошик|кошика|кошику|відкинути|відкиньте|відхилити зміни|скинути|скиньте|скидання|деінсталювати|деінсталюйте|вийти|вийдіть|вихід із системи|вихід з облікового запису|скасувати підписку|скасувати передплату|скасуйте підписку|скасуйте передплату|відписатися|відписатись|підтвердити|підтвердьте|підтверджую|підтверджувати|дозволити|дозвольте|дозволяти|надати доступ|авторизувати|схвалити|схваліть|замінити|замініть|замінювати|перезаписати|перезапишіть|відповісти|відповідь|відповідайте|відповісти всім|пожертвувати|пожертвуйте|задонатити|донат|внести пожертву|підписатися|підписатись|підпишіться|передплатити|виконати|виконайте|запустити|запустіть|(від)?форматувати|(від)?форматуйте|забронювати|забронюйте|бронювати|не зберігати|не зберегти|не зберігайте|(в|у) смітник|(очистити|спорожнити) смітник|розрахуватися|розрахуватись|поповнити|поповніть|перерахувати|перерахуйте|до оплати|до сплати|відіслати|відішліть|подати|подайте|оприлюднити|оприлюдніть|знищити|знищіть|скасувати (доступ|дозвіл)|надавати доступ",
        ]
        .join("|");
        Regex::new(&format!(r"(?i)\b({pattern})\b")).unwrap()
    })
}

/// Menu items that share, fill in saved passwords, record, print at once or run other programs, on top of is_risky.
fn risky_menu_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(clear|revert|share|autofill|eject|force quit|services|scripts?|install|update|restart|shut down|power off|end task|burn|import|record|dictation|cast|always open with|connect to server|export browsing data|close all)\b|(?i)print$|(?i)print one copy")
            .unwrap()
    })
}

/// The same in the other languages, in the words that menus use. Left out because they are harmless as often: "Rétablir" is Redo, "Geri Dön" is
/// Go back, "Herstel" is Undo, "Przywróć" is Redo, "Обновить" and "Aktualisieren" are Refresh.
fn risky_menu_abroad_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let pattern = [
            r"teilen|freigeben|auto(matisch|\.) ausfüllen|auswerfen|sofort beenden|dienste|skripte?|skripts|installieren|updates?|softwareupdate|neu starten|neustart|herunterfahren|ausschalten|brennen|importieren|aufnehmen|aufzeichnen|diktat|diktieren|streamen|immer öffnen mit|mit server verbinden|alle schließen|letzten version",
            r"partager|remplissage automatique|éjecter|forcer à quitter|services|installer|mettre à jour|mises? à jour|redémarrer|éteindre|arrêter l['’]ordinateur|graver|importer|enregistrer (l['’](audio|écran)|le son|la vidéo)|enregistrement (audio|vidéo|de l['’]écran)|dictée|caster|toujours ouvrir avec|se connecter au serveur|tout fermer|fermer tout|revenir à la version",
            r"compartir|autorrelleno|autorrellenar|expulsar|forzar salida|servicios|instalar|actualizaci(ón|ones)|actualizar (ahora|todo|el software)|reiniciar|apagar|grabar|importar|dictado|dictar|enviar pantalla|abrir siempre con|conectar con el servidor|cerrar todo|restaurar|volver a la versión|limpiar",
            r"compartilhar|partilhar|preenchimento automático|ejetar|forçar encerrar|serviços|atualizaç(ão|ões)|atualizar (agora|tudo)|instalar|importar|reiniciar|apagar|desligar|encerrar o sistema|gravar|ditado|ditar|transmitir|abrir sempre com|conectar ao servidor|fechar (todas|tudo)|reverter|limpar",
            r"condividi|inserimento automatico|espelli|uscita forzata|servizi|installa|aggiornament[oi]|aggiorna (ora|tutto)|riavvia|spegni|masterizza|importa|registra|dettatura|detta|trasmetti|apri sempre con|connetti al server|chiudi tutt[oei]|svuota",
            r"поделиться|автозаполнение|извлечь|завершить принудительно|службы|скрипты?|установить|обновлени[ея]|обновить (сейчас|все|ПО)|перезагрузка|перезагрузить (компьютер|систему)|перезапустить|завершени[ея] работы|завершить работу|выключить компьютер|записать|импорт|импортировать|запись (аудио|звука|видео|экрана)|диктовк[аиу]|транслировать|всегда открывать в программе|подключение к серверу|закрыть все|вернуться к сохран[её]нному",
            r"otomatik doldur(ma)?|çıkar|çıkmaya zorla|servisler|betik(ler)?|(uygulamayı|güncellemeyi|indir ve) yükle|(uygulamayı|programı|yazılımı) kur|kurulum|güncelle(me|meler|meleri)?|yeniden başlat|sistemi kapat|bilgisayarı kapat|diske bas|[iİ]çe aktar|kayıt yap|ses kaydı|ekran kaydı|dikte|yayınla|her zaman birlikte aç|sunucuya bağlan|tümünü kapat",
            r"deel|delen|vul automatisch in|automatisch invullen|forceer stop|voorzieningen|installeer|installeren|werk bij|bijwerken|software-update|herstart|herstarten|start opnieuw op|opnieuw opstarten|zet uit|(computer|systeem) (afsluiten|uitschakelen)|brand|importeer|importeren|neem .*op|opnemen|dicteerfunctie|dicteren|casten|open altijd met|verbinden met server|sluit alles?|alles sluiten|vorige versie",
            r"udostępnij|wypełnianie|wysuń|wymuś koniec|usługi|skrypty?|(za)?instaluj|uaktualnij|aktualizuj|uaktualnieni[ae]|aktualizacj[aei]|zamknij system|wyłącz (komputer|system)|nagraj|importuj|importowanie|zarejestruj|dyktowanie|dyktuj|przesyłaj|zawsze otwieraj w|połącz się z serwerem|zamknij wszystkie",
            r"поширити|автозаповнення|вийняти|примусово завершити|сервіси|скрипти?|інсталювати|встановити|оновлення|оновити (зараз|всі|ПЗ)|перезапустити|перезавантажити комп['’ʼ]ютер|вимкнути комп['’ʼ]ютер|завершити роботу|перезавантаження|записати|запис (звуку|екрана|відео)|імпорт|імпортувати|диктування|транслювати|завжди відкривати|під['’ʼ]єднання до сервера|закрити всі|повернутися до збереженого",
            r"مشاركة|التعبئة التلقائية|إخراج|فرض (ال)?إنهاء|الخدمات|البرامج النصية|(ال)?تحديثات|تحديث (البرامج|النظام|الآن)|إعادة (ال)?تشغيل|إيقاف التشغيل|استيراد|الإملاء|إملاء|اتصال بالخادم|إغلاق الكل|إعادة لحالة الحفظ",
        ]
        .join("|");
        // "Drucken…" only opens a window, "Drucken" may print at once
        let at_once = r"drucken|imprimer|imprimir|stampa|печать|напечатать|yazdır|druk af|afdrukken|drukuj|друкувати|друк|طباعة|(تنزيل و)?تثبيت|تسجيل( (ال)?صوت| الشاشة)?";
        Regex::new(&format!(r"(?i)\b({pattern})\b|\b({at_once})$")).unwrap()
    })
}

fn invisible_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[\p{Cf}\p{Mn}\p{Me}\u{0640}]+").unwrap())
}

fn camel_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"([a-z])([A-Z])").unwrap())
}

/// Folds NFKC compatibility forms (fullwidth, math letters, ligatures, Arabic presentation forms) to base chars.
fn fold_compat(c: char, out: &mut String) {
    let u = c as u32;
    match u {
        0xFF01..=0xFF5E => out.push((u - 0xFEE0) as u8 as char),
        0x00A0 | 0x2000..=0x200A | 0x202F | 0x205F | 0x3000 => out.push(' '),
        0xFB00 => out.push_str("ff"),
        0xFB01 => out.push_str("fi"),
        0xFB02 => out.push_str("fl"),
        0xFB03 => out.push_str("ffi"),
        0xFB04 => out.push_str("ffl"),
        0xFB05 | 0xFB06 => out.push_str("st"),
        // circled Latin letters
        0x24B6..=0x24CF => out.push((b'A' + (u - 0x24B6) as u8) as char),
        0x24D0..=0x24E9 => out.push((b'a' + (u - 0x24D0) as u8) as char),
        // 13 consecutive 52-letter math blocks (bold, italic, script, fraktur, double-struck, sans, mono)
        0x1D400..=0x1D6A3 => {
            let off = (u - 0x1D400) % 52;
            let base = if off < 26 { b'A' + off as u8 } else { b'a' + (off - 26) as u8 };
            out.push(base as char);
        }
        0x1D7CE..=0x1D7FF => out.push((b'0' + ((u - 0x1D7CE) % 10) as u8) as char),
        0x210E => out.push('h'),
        // Cyrillic homoglyphs used to disguise Latin buttons ("Sеnd", "Рау")
        0x0430 => out.push('a'),
        0x0435 => out.push('e'),
        0x043E => out.push('o'),
        0x0440 => out.push('p'),
        0x0441 => out.push('c'),
        0x0443 => out.push('y'),
        0x0445 => out.push('x'),
        0x0456 => out.push('i'),
        0x0410 => out.push('A'),
        0x0412 => out.push('B'),
        0x0415 => out.push('E'),
        0x041A => out.push('K'),
        0x041C => out.push('M'),
        0x041D => out.push('H'),
        0x041E => out.push('O'),
        0x0420 => out.push('P'),
        0x0421 => out.push('C'),
        0x0422 => out.push('T'),
        0x0425 => out.push('X'),
        0x0406 => out.push('I'),
        // Arabic Presentation Forms-B isolated/final/initial/medial glyphs
        0xFE81..=0xFE82 => out.push('آ'),
        0xFE83..=0xFE84 => out.push('أ'),
        0xFE87..=0xFE88 => out.push('إ'),
        0xFE8D..=0xFE8E => out.push('ا'),
        0xFE8F..=0xFE92 => out.push('ب'),
        0xFE93..=0xFE94 => out.push('ة'),
        0xFE95..=0xFE98 => out.push('ت'),
        0xFE99..=0xFE9C => out.push('ث'),
        0xFE9D..=0xFEA0 => out.push('ج'),
        0xFEA1..=0xFEA4 => out.push('ح'),
        0xFEA5..=0xFEA8 => out.push('خ'),
        0xFEA9..=0xFEAA => out.push('د'),
        0xFEAB..=0xFEAC => out.push('ذ'),
        0xFEAD..=0xFEAE => out.push('ر'),
        0xFEAF..=0xFEB0 => out.push('ز'),
        0xFEB1..=0xFEB4 => out.push('س'),
        0xFEB5..=0xFEB8 => out.push('ش'),
        0xFEB9..=0xFEBC => out.push('ص'),
        0xFEBD..=0xFEC0 => out.push('ض'),
        0xFEC1..=0xFEC4 => out.push('ط'),
        0xFEC5..=0xFEC8 => out.push('ظ'),
        0xFEC9..=0xFECC => out.push('ع'),
        0xFECD..=0xFED0 => out.push('غ'),
        0xFED1..=0xFED4 => out.push('ف'),
        0xFED5..=0xFED8 => out.push('ق'),
        0xFED9..=0xFEDC => out.push('ك'),
        0xFEDD..=0xFEE0 => out.push('ل'),
        0xFEE1..=0xFEE4 => out.push('م'),
        0xFEE5..=0xFEE8 => out.push('ن'),
        0xFEE9..=0xFEEC => out.push('ه'),
        0xFEED..=0xFEEE => out.push('و'),
        0xFEEF..=0xFEF0 => out.push('ى'),
        0xFEF1..=0xFEF4 => out.push('ي'),
        _ => out.push(c),
    }
}

/// Recomposes decomposed European/Arabic accents before stripping remaining combining marks.
fn compose_accent(base: char, mark: char) -> Option<char> {
    Some(match (base, mark) {
        ('a', '\u{0300}') => 'à', ('A', '\u{0300}') => 'À',
        ('a', '\u{0301}') => 'á', ('A', '\u{0301}') => 'Á',
        ('a', '\u{0302}') => 'â', ('A', '\u{0302}') => 'Â',
        ('a', '\u{0303}') => 'ã', ('A', '\u{0303}') => 'Ã',
        ('a', '\u{0308}') => 'ä', ('A', '\u{0308}') => 'Ä',
        ('e', '\u{0300}') => 'è', ('E', '\u{0300}') => 'È',
        ('e', '\u{0301}') => 'é', ('E', '\u{0301}') => 'É',
        ('e', '\u{0302}') => 'ê', ('E', '\u{0302}') => 'Ê',
        ('e', '\u{0308}') => 'ë', ('E', '\u{0308}') => 'Ë',
        ('i', '\u{0300}') => 'ì', ('I', '\u{0300}') => 'Ì',
        ('i', '\u{0301}') => 'í', ('I', '\u{0301}') => 'Í',
        ('i', '\u{0302}') => 'î', ('I', '\u{0302}') => 'Î',
        ('i', '\u{0308}') => 'ï', ('I', '\u{0308}') => 'Ï',
        ('o', '\u{0300}') => 'ò', ('O', '\u{0300}') => 'Ò',
        ('o', '\u{0301}') => 'ó', ('O', '\u{0301}') => 'Ó',
        ('o', '\u{0302}') => 'ô', ('O', '\u{0302}') => 'Ô',
        ('o', '\u{0303}') => 'õ', ('O', '\u{0303}') => 'Õ',
        ('o', '\u{0308}') => 'ö', ('O', '\u{0308}') => 'Ö',
        ('u', '\u{0300}') => 'ù', ('U', '\u{0300}') => 'Ù',
        ('u', '\u{0301}') => 'ú', ('U', '\u{0301}') => 'Ú',
        ('u', '\u{0302}') => 'û', ('U', '\u{0302}') => 'Û',
        ('u', '\u{0308}') => 'ü', ('U', '\u{0308}') => 'Ü',
        ('c', '\u{0327}') => 'ç', ('C', '\u{0327}') => 'Ç',
        ('n', '\u{0303}') => 'ñ', ('N', '\u{0303}') => 'Ñ',
        ('ا', '\u{0653}') => 'آ',
        ('ا', '\u{0654}') => 'أ',
        ('ا', '\u{0655}') => 'إ',
        _ => return None,
    })
}

fn visible_label(label: &str) -> String {
    let mut folded = String::with_capacity(label.len());
    for c in label.chars() {
        // drop format chars first so an invisible char cannot split a base letter from its accent
        if matches!(c, '\u{0640}' | '\u{00AD}' | '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}') {
            continue;
        }
        if let Some(prev) = folded.chars().last()
            && let Some(composed) = compose_accent(prev, c)
        {
            folded.pop();
            folded.push(composed);
            continue;
        }
        fold_compat(c, &mut folded);
    }
    invisible_re().replace_all(&folded, "").into_owned()
}

/// "Call Anna", but not "Call log".
fn calls_somebody(label: &str) -> bool {
    const NOUNS: &str = "log|logs|history|list|settings|center|centre|recording|recordings|details|info|forwarding|waiting|duration|quality|volume|screen|sheet|stack|options|notes|summary|transcript|type|to|for|of|ended|in|is|was";
    let low = label.to_lowercase();
    let words: Vec<&str> = low.split_whitespace().skip_while(|w| matches!(*w, "video" | "voice" | "audio")).collect();
    words.len() > 1 && words[0] == "call" && !NOUNS.split('|').any(|n| n == words[1])
}
/// Calls, contracts, trials that cost money later, blocking and the like, only when it is all the button says: "Call", not "Call log"; "Accept", not "Accept all cookies".
/// Left out: "Aceptar" is OK in Spanish, "Ara" is Search in Turkish, "Ligar" is Turn on in Portuguese,
/// "Recharger" is Reload in French, "İptal et" is Cancel in Turkish.
fn risky_whole_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let pattern = [
            r"(start |make )?(a )?(audio |video |voice )?call( now| back)?|(i )?(accept|agree)( (and|&) continue)?",
            r"(zurück|jetzt )?anrufen|(video|sprach|audio)?anruf( starten)?|akzeptieren|annehmen|(ich )?(stimme zu|zustimmen)|(akzeptieren|zustimmen) und (weiter|fortfahren)",
            r"(r)?appeler|appel (audio|vidéo|vocal)|accepter|j['’]accepte|accepter et continuer",
            r"llamar( ahora)?|videollamada|llamada( de (voz|v[ií]deo))?|acepto|estoy de acuerdo|aceptar y continuar",
            r"videochamada|chamada|(chamada|ligação) de (voz|vídeo)|concordar|aceitar|aceito|concordo|aceitar e continuar",
            r"(ri)?chiama( ora)?|videochiamata|chiamata( (vocale|audio|video))?|accetta|accetto|accetta e continua",
            r"(по|пере)звонить|(видео|аудио)?звонок|вызов|принять|принимаю|согласен|согласна|принять и продолжить",
            r"(sesli|görüntülü) ara(ma)?|kabul (et|ediyorum)|kabul et ve devam et",
            r"(terug|nu )?bellen|bel|nodig .+ uit|videogesprek|(audio|video|spraak)oproep|accepteren|accepteer|(ik ga )?akkoord|accepteren en doorgaan",
            r"(za|od)dzwoń|zadzwonić|połączenie (głosowe|wideo)|rozmowa wideo|(za)?akceptuj|akceptuję|zgadzam się",
            r"(за|пере)телефонувати|подзвонити|(відео|аудіо)?дзвінок|виклик|прийняти|приймаю|погоджуюся|погоджуюсь",
            r"اتصل( الآن)?|مكالمة( (صوتية|مرئية|فيديو))?|قبول|أقبل|أوافق|موافقة|رد|رد على .+|إعادة التعيين( .+)?|كتابة فوق|استبدال الملف",
            r"(r?appeler|llamar a|(ri)?chiama|(по|пере)звонить|bel|zadzwoń do|(за|пере)телефонувати|подзвонити) \S.*|اتصل ب\S.*|.*\S (anrufen|bellen)",
            r"(start|begin|try)( (my|your))? (free )?trial|start for free|upgrade( now| plan| to (pro|premium|plus))?|(e-?)?sign( now| document)?|invite( (people|friends|members|to .+))?|block( (user|contact|sender|.+ and report))?|report( (spam|abuse|user|post|message|and block))|deactivate( account)?|close account|leave (group|channel|server|team|chat|meeting and .+)|book( now)?|revoke( access)?|top up|renew( now)?|rent( now)?",
            r"(jetzt )?kostenlos testen|probeabo starten|testphase starten|upgraden|auf (pro|premium|plus) upgraden|unterschreiben|unterzeichnen|signieren|einladen|(.+ )?blockieren|spam melden|konto (schließen|deaktivieren)|(gruppe|kanal|server|team|chat) verlassen|(jetzt )?buchen|jetzt reservieren|auszahlen|(zugriff|einwilligung) widerrufen|zugriff entziehen|einreichen|kommentieren|guthaben aufladen|verlängern",
            r"passer (la )?commande|(commencer|démarrer) l['’]essai( gratuit)?|essayer gratuitement|passer à (premium|pro|plus|la version .+)|signer|inviter( .+)?|bloquer( .+)?|signaler( .+)?|(fermer|désactiver) (le|mon) compte|quitter (le|la) (groupe|canal|serveur|discussion)|réserver( maintenant)?|révoquer( .+)?|soumettre|commenter|recharger (le|mon) compte|renouveler",
            r"(realizar|hacer|tramitar) (el )?pedido|(iniciar|empezar) (la )?prueba( gratuita| gratis)?|probar gratis|mejorar (el )?plan|(hazte|pasar a|pásate a) (premium|pro|plus)|firmar|invitar( a .+)?|bloquear|bloquear a .+|bloquear .*(usuari|contacto|remitente|participante|persona|llamada|número).*|denunciar( .+)?|(cerrar|desactivar) (la )?cuenta|(salir del|abandonar el) (grupo|canal|chat)|reservar( ahora)?|retirar (dinero|fondos|saldo)|revocar( .+)?|presentar|comentar|recargar saldo|renovar( ahora)?",
            r"(effettua|conferma|completa) (l['’])?ordine|(inizia|avvia) (la )?prova( gratuita)?|prova gratis|passa a (premium|pro|plus)|firma (ora|(il )?documento|e invia)|invita( .+)?|blocca|blocca e segnala.*|blocca .*(utent|contatt|mittent|partecipant|person|chiamat|numer).*|segnala( .+)?|(chiudi|disattiva) (l['’])?account|(abbandona|esci dal) (il )?(gruppo|canale)|prenota( ora)?|preleva|revoca( .+)?|commenta|ricarica (saldo|credito|conto)|rinnova( ora)?|lascia il gruppo",
            r"(iniciar|começar) (o )?(teste|período de teste)( grátis| gratuito)?|testar grátis|(fazer|faça) upgrade|(seja|assine o) (premium|pro|plus)|convidar( .+)?|bloquear e denunciar.*|bloquear .*(usuári|contato|remetente|participante|pessoa|chamada|número).*|denunciar( .+)?|(encerrar|desativar|fechar) (a )?conta|sair do (grupo|canal)|reservar( agora)?|sacar|resgatar|revogar( .+)?|comentar|recarregar saldo|renovar( agora)?",
            r"начать (бесплатный )?пробный период|попробовать бесплатно|улучшить (план|тариф)|перейти на (premium|pro|plus|премиум)|подписать( документ)?|пригласить( .+)?|заблокировать( .+)?|пожаловаться( .+)?|закрыть сч[её]т|(деактивировать|закрыть) (аккаунт|уч[её]тную запись)|(покинуть|выйти из) (группу|группы|чата|канала)|вывести (деньги|средства)|отозвать( .+)?|(про)?комментировать|пополнить( .+)?|продлить( .+)?|блокировать",
            r"siparişi (tamamla|onayla|ver)|(ücretsiz )?denemeyi başlat|ücretsiz dene|(planı )?yükselt|(premium|pro|plus)['’]?[ay]a geç|imzala|davet et|.+ davet et|(.+ )?engelle|şikayet et|hesabı (kapat|devre dışı bırak)|(gruptan|kanaldan) (çık|ayrıl)|rezervasyon yap|para (çek|yükle)|bakiye yükle|erişimi iptal et|yorum yap|yenile ve öde|telefon et",
            r"إتمام (الطلب|الشراء)|تأكيد الطلب|(ابدأ|بدء) (الفترة|النسخة) التجريبية|جر[ّ]?ب مجان[اً]+|ترقية( .+)?|توقيع|وق[ّ]?ع|دعوة( .+)?|حظر( .+)?|إبلاغ( .+)?|الإبلاغ عن .+|إغلاق الحساب|تعطيل الحساب|مغادرة( .+)?|احجز( الآن)?|حجز|سحب (الأموال|الرصيد|المبلغ)|إبطال( .+)?|تعليق|شحن الرصيد|تجديد( .+)?",
            r"(gratis )?proefperiode starten|(start )?gratis (proefperiode|proberen)|probeer gratis|upgraden( naar .+)?|(onder)?tekenen|onderteken|uitnodigen|.+ uitnodigen|blokkeren|blokkeer( .+)?|.+ blokkeren|rapporteren|rapporteer( .+)?|account (sluiten|deactiveren)|(groep|kanaal|server|chat) verlaten|geld opnemen|(saldo )?opwaarderen|intrekken|verlengen|huren|huur nu",
            r"rozpocznij (bezpłatny |darmowy )?okres próbny|wypróbuj (za darmo|bezpłatnie)|ulepsz( .+)?|przejdź na (premium|pro|plus)|podpisz( .+)?|zaproś( .+)?|zablokuj|(za)?blokuj .*(użytkownik|kontakt|nadawc|uczestnik|osob|numer|rozmówc).*|dezaktywuj( .+)?|opuść (grupę|kanał|serwer|czat)|cofnij (dostęp|zgodę)|odnów( .+)?|blokuj",
            r"почати (безкоштовний |безплатний )?пробний період|спробувати безкоштовно|покращити план|перейти на (premium|pro|plus|преміум)|підписати( .+)?|запросити( .+)?|заблокувати( .+)?|поскаржитис[яь]( .+)?|(закрити|деактивувати) (рахунок|обліковий запис|акаунт)|(покинути|вийти з) (групу|групи|чату|каналу)|вивести (гроші|кошти)|відкликати( .+)?|(про)?коментувати|подовжити( .+)?|блокувати",
        ]
        .join("|");
        Regex::new(&format!(r"(?i)^\s*({pattern})[\s.…!]*$")).unwrap()
    })
}

/// "Delete", "Send", "Jetzt kaufen", …: words on buttons, in seven languages.
pub fn is_risky(label: &str) -> bool {
    // what the eye reads: no invisible characters, "deleteAccount" and "delete_account" as words
    let seen = visible_label(label);
    let underscored = seen.replace('_', " ");
    let words = camel_re().replace_all(&underscored, "$1 $2");
    // visible_label makes Latin letters of Cyrillic ones that look the same; a Russian word needs its own
    let own = invisible_re().replace_all(label, "");
    // "SATIN AL": the small letter of a Turkish I is ı
    let turkish = own.replace('I', "ı").replace('İ', "i");
    [seen.as_str(), words.as_ref(), own.as_ref(), turkish.as_str()]
        .into_iter()
        .any(|text| risky_label_re().is_match(text) || risky_abroad_re().is_match(text) || risky_whole_re().is_match(text) || calls_somebody(text))
}

/// Whole words or whole phrases: "Archive Utility" is not Arc; "cmd.exe" is cmd.
pub fn named(app: &str, list: &[&str]) -> bool {
    let low = app.to_lowercase();
    let words: Vec<&str> = low
        .split_whitespace()
        .map(|w| w.strip_suffix(".exe").unwrap_or(w))
        .collect();
    list.iter().any(|&entry| {
        if !entry.contains(' ') {
            words.contains(&entry)
        } else {
            let parts: Vec<&str> = entry.split_whitespace().collect();
            !parts.is_empty() && words.windows(parts.len()).any(|w| w == parts.as_slice())
        }
    })
}

pub fn is_terminal(app: &str) -> bool {
    app == crate::os::UNKNOWN || named(app, TERMINALS)
}

pub fn is_browser(app: &str) -> bool {
    named(app, BROWSERS)
}

fn is_file_manager(app: &str) -> bool {
    if named(app, &["internet explorer"]) {
        return false;
    }
    let low = app.trim().to_lowercase();
    let base = low.strip_suffix(".exe").unwrap_or(&low);
    base == "explorer" || named(app, FILE_MANAGERS)
}

fn is_desktop(front: &Front) -> bool {
    let app = front.app.trim().to_lowercase();
    let win = front.window.trim().to_lowercase();
    (app.is_empty() && win.is_empty()) || app == "desktop" || win == "program manager"
}

fn is_run_box(front: &Front) -> bool {
    if is_browser(&front.app) {
        return false;
    }
    let app = front.app.trim().to_lowercase();
    let win = front.window.trim().to_lowercase();
    // the box behind Windows+R, as Windows calls it in the languages of the menu
    let run = |s: &str| {
        matches!(s, "run" | "run a command" | "run command" | "ausführen" | "exécuter" | "ejecutar" | "esegui" | "executar" | "uitvoeren" | "uruchamianie"
            | "выполнить" | "çalıştır" | "виконати" | "запуск" | "تشغيل")
    };
    run(&app) || run(&win)
}

/// The checks here know programs by their English names. "Терминал" and "Einstellungen" are known by one of their other names, which then stands for them.
pub fn plain_name(shown: String, others: &[&str]) -> String {
    let known = |n: &str| {
        is_terminal(n) || is_browser(n) || is_file_manager(n) || is_settings_app(n) || named(n, RISKY_ADMIN_APPS) || named(n, LAUNCHERS)
            || key_sends("return", n, "") || n.eq_ignore_ascii_case("mail")
    };
    if known(&shown) { shown } else { others.iter().find(|n| known(n)).map_or(shown, |n| n.to_string()) }
}

/// Terminals plus Run box, Registry Editor, Services, Task Manager, Group Policy, Disk Management, GParted, updaters.
pub fn is_risky_place(front: &Front) -> bool {
    if is_terminal(&front.app) || is_run_box(front) || named(&front.app, RISKY_ADMIN_APPS) {
        return true;
    }
    // MMC tools ("Services", "Disk Management", "Group Policy") often report their name only in the window title
    !is_browser(&front.app) && named(&front.window, RISKY_ADMIN_APPS)
}

fn is_launcher(front: &Front) -> bool {
    let app = front.app.trim().to_lowercase();
    let base = app.strip_suffix(".exe").unwrap_or(&app);
    matches!(base, "start" | "start menu" | "search" | "searchhost" | "windows search")
        || named(&front.app, LAUNCHERS)
}

fn is_settings_app(app: &str) -> bool {
    let low = app.trim().to_lowercase();
    let base = low.strip_suffix(".exe").unwrap_or(&low);
    matches!(
        base,
        "settings"
            | "system settings"
            | "systemsettings"
            | "gnome settings"
            | "gnome-control-center"
            | "control panel"
            | "control center"
            | "settings manager"
            | "xfce4-settings-manager"
            | "cinnamon settings"
            | "windows security"
            // small old windows of Windows, by the names of their programs
            | "netplwiz"
            | "optionalfeatures"
            // like GNOME's before 46: the window does not say which page is open, so every one asks
            | "budgie-control-center"
            // Xfce, MATE and LXQt open each page as a program of its own; these are the ones to be careful with
            | "xfce4-settings-editor"
            | "xfce4-session-settings"
            | "xfce4-mime-settings"
            | "xfce4-screensaver-preferences"
            | "users-admin"
            | "mate-control-center"
            | "mate-about-me"
            | "mate-user-admin"
            | "mate-session-properties"
            | "mate-screensaver-preferences"
            | "mate-default-applications-properties"
            | "lxqt-config"
            | "lxqt-admin-user"
            | "lxqt-config-session"
            | "lxqt-config-file-associations"
    ) || base.starts_with("systemproperties") // the pages of "System Properties", a program each
        || base.starts_with("cinnamon-settings") // "cinnamon-settings privacy", "cinnamon-settings.py", "cinnamon-settings-users"
}

/// Settings pages about privacy, accounts, security, reset, updates (or unknown/non-English titles) are guarded.
pub fn guards_privacy(app: &str, window: &str) -> bool {
    if !is_settings_app(app) {
        return false;
    }
    if app.trim().eq_ignore_ascii_case("windows security") {
        return true;
    }
    let raw = window.trim();
    if raw.is_empty() {
        return true;
    }
    // GNOME hides hyphens in long French names, Windows marks for the direction in Arabic ones
    let low = raw.to_lowercase().replace(['\u{ad}', '\u{200e}', '\u{200f}'], "");
    let mut page = low.as_str();
    for sep in [" — ", " – ", " - "] {
        if let Some((a, b)) = page.split_once(sep) {
            if matches!(a, "settings" | "system settings") {
                page = b.trim();
                break;
            }
            if matches!(b, "settings" | "system settings") {
                page = a.trim();
                break;
            }
        }
    }
    if GUARDED_SETTINGS_WORDS.iter().any(|w| page.contains(w)) {
        return true;
    }
    // "System > Display", the way Windows shows it
    // every part must be harmless: "Allgemein" is, but not in "Datenschutz > Allgemein"
    // and "System" alone may be the page with the users
    const SYSTEM: &[&str] = &["system", "النظام", "sistema", "système", "systeem", "система", "sistem"];
    let parts: Vec<&str> = page.split(" > ").collect();
    parts.last().is_none_or(|p| SYSTEM.contains(p)) || !parts.iter().all(|p| PLAIN_SETTINGS.contains(p) || PLAIN_SETTINGS_ABROAD.contains(p))
}

/// Parses a shortcut like "ctrl+shift+n", "alt+f4", "Return", "Shift + 3".
fn parse_key(combo: &str) -> Option<(&'static str, u8)> {
    let mut plain: String = combo
        .to_lowercase()
        .chars()
        .filter(|c| *c != ' ' && *c != '_')
        .collect();
    plain = plain.replace("arrow", "");
    if plain.ends_with("++") {
        plain.pop();
        plain.push('=');
    }
    if plain.is_empty() {
        return None;
    }
    let mut parts: Vec<&str> = plain.split('+').collect();
    // "+" alone must fail
    let last = parts.pop()?;
    let key = match last {
        "a" => "a", "b" => "b", "c" => "c", "d" => "d", "e" => "e", "f" => "f", "g" => "g",
        "h" => "h", "i" => "i", "j" => "j", "k" => "k", "l" => "l", "m" => "m", "n" => "n",
        "o" => "o", "p" => "p", "q" => "q", "r" => "r", "s" => "s", "t" => "t", "u" => "u",
        "v" => "v", "w" => "w", "x" => "x", "y" => "y", "z" => "z",
        "0" => "0", "1" => "1", "2" => "2", "3" => "3", "4" => "4", "5" => "5", "6" => "6",
        "7" => "7", "8" => "8", "9" => "9",
        "," | "comma" => ",", "." | "period" => ".", "/" | "slash" => "/",
        "=" | "plus" | "equal" | "equals" => "=", "-" | "minus" => "-",
        "[" => "[", "]" => "]", ";" => ";", "'" => "'", "\\" => "\\", "`" => "`",
        "return" | "enter" => "return",
        "tab" => "tab",
        "space" => "space",
        "backspace" => "backspace",
        "delete" | "del" | "forwarddelete" => "delete",
        "esc" | "escape" => "esc",
        "left" => "left", "right" => "right", "up" => "up", "down" => "down",
        "pageup" => "pageup", "pagedown" => "pagedown", "home" => "home", "end" => "end",
        "f1" => "f1", "f2" => "f2", "f3" => "f3", "f4" => "f4", "f5" => "f5", "f6" => "f6",
        "f7" => "f7", "f8" => "f8", "f9" => "f9", "f10" => "f10", "f11" => "f11", "f12" => "f12",
        _ => return None,
    };
    let mut flags = 0u8;
    for m in parts {
        match m {
            // models trained on Macs still write cmd; OS maps it to Ctrl
            "ctrl" | "control" | "cmd" | "command" => flags |= CTRL,
            "shift" => flags |= SHIFT,
            "alt" | "option" | "opt" => flags |= ALT,
            "win" | "windows" | "super" | "meta" => flags |= SUPER,
            _ => return None,
        }
    }
    Some((key, flags))
}

/// One kind of line break, and no control characters: they act like keys (Return, Delete) in some apps.
pub fn plain_text(s: &str) -> String {
    let mut out = s.replace("\r\n", "\n");
    for c in ['\r', '\u{2028}', '\u{2029}', '\u{0085}', '\u{000B}', '\u{000C}'] {
        out = out.replace(c, "\n");
    }
    out.chars().filter(|&c| c == '\n' || c == '\t' || !c.is_control()).collect()
}

/// More chat programs, as whole words of the program's name: "Online" is not Line.
#[rustfmt::skip]
const CHAT_APPS: &[&str] = &["fractal", "dino", "polari", "chats", "chatty", "neochat", "konversation", "kaidan", "beeper", "threema", "wire", "line", "kakaotalk", "weixin", "微信", "webex", "rocket.chat", "hexchat", "pidgin", "gajim", "ferdium", "rambox", "franz", "nheko", "quassel", "phoneexperiencehost", "phone link"];

/// In a chat or mail app Return (or Ctrl+Enter) sends, with no "Send" button being clicked.
pub fn key_sends(key: &str, app: &str, window: &str) -> bool {
    let Some((code, flags)) = parse_key(key) else { return false };
    if code != "return" {
        return false;
    }
    if flags & CTRL != 0 {
        return true;
    }
    if flags & (SHIFT | ALT) != 0 {
        return false; // new line
    }
    let name = app.to_lowercase();
    let place = format!("{name} {}", window.to_lowercase());
    const CHATS: &[&str] = &[
        "whatsapp",
        "telegram",
        "slack",
        "discord",
        "messenger",
        "instagram",
        "viber",
        "wechat",
        "mattermost",
        "google chat",
        "element",
        "zulip",
    ];
    // everyday words in a page title ("Signal processing"): check app name only
    const APP_ONLY: &[&str] = &["messages", "signal", "teams", "skype", "zoom"];
    CHATS.iter().any(|w| place.contains(w)) || APP_ONLY.iter().any(|w| name.contains(w)) || named(app, CHAT_APPS)
}

/// What a key would do that the user must allow first; None if nothing.
pub fn key_risk(text: &str, front: &Front, focus: &Focus) -> Option<String> {
    let key = if text == " " {
        "space"
    } else if plain_text(text).contains('\n') {
        "return"
    } else {
        text
    };
    let parsed = parse_key(key);
    let browser = is_browser(&front.app);
    let hash = key == "#" || parsed == Some(("3", SHIFT));
    let writing = focus.writing;
    if browser && !writing && hash {
        return Some(format!("press {key} in {} (deletes in some mail pages)", front.app));
    }
    let (code, flags) = parsed?;
    if key_sends(key, &front.app, &front.window) {
        return Some(format!("send with Return in {}", front.app));
    }
    let app_low = front.app.to_lowercase();
    let win_low = front.window.to_lowercase();
    if code == "s" && flags == ALT && (app_low.contains("outlook") || win_low.contains("outlook")) {
        return Some("send this mail".into());
    }
    if code == "d" && flags & (CTRL | SHIFT) == (CTRL | SHIFT) && app_low == "mail" {
        return Some("send this mail".into());
    }
    if code == "q" && flags & (CTRL | SHIFT) == (CTRL | SHIFT) {
        return Some("log out".into());
    }
    if matches!(code, "delete" | "backspace") && flags & (CTRL | ALT) == (CTRL | ALT) {
        return Some("log out".into());
    }
    if code == "f4" && flags == ALT && is_desktop(front) {
        return Some("shut down or log out".into());
    }
    if (code == "r" && flags & SUPER != 0) || (code == "f2" && flags == ALT) {
        return Some("open the Run box".into());
    }
    if code == "x" && flags & SUPER != 0 {
        return Some("open the system menu".into());
    }
    if (is_risky_place(front) || focus.label.to_lowercase().contains("terminal"))
        && (code == "return" || (flags & CTRL != 0 && matches!(code, "j" | "m" | "o")))
    {
        return Some(format!("run this in {}", front.app));
    }
    if code == "return" && is_launcher(front) {
        return Some(format!("press Return in {}", front.app));
    }
    if ((code == "f5" && flags == 0) || (code == "r" && flags == CTRL))
        && named(&front.app, &["powershell ise", "script editor", "shortcuts"])
    {
        return Some(format!("run this in {}", front.app));
    }
    // a search box is a single line; a bigger box in a page is a post, a comment or a message
    let role_low = focus.role.to_lowercase();
    let is_text_area = matches!(role_low.as_str(), "textarea" | "axtextarea" | "text area")
        || (writing && role_low == "document");
    if code == "return"
        && browser
        && (is_text_area || (writing && (is_risky(&front.window) || is_risky(&focus.label))))
    {
        return Some(format!("press Return in “{}”", front.window));
    }
    if matches!(code, "return" | "space") && !writing && is_risky(&focus.label) {
        return Some(format!("press “{}”", focus.label));
    }
    let fm = is_file_manager(&front.app);
    if (code == "delete" && (!writing || (fm && flags & SHIFT != 0)))
        || (code == "backspace" && !writing)
        || (code == "d" && flags & CTRL != 0 && fm)
    {
        return Some(format!("delete the selection in {}", front.app));
    }
    None
}

fn url_host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let hostport = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if let Some(inner) = hostport.strip_prefix('[') {
        inner.split(']').next()?
    } else {
        hostport.split(':').next()?
    };
    if host.is_empty() { None } else { Some(host.to_lowercase()) }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(hex) = std::str::from_utf8(&b[i + 1..i + 3])
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

fn prefix_chars(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// The browser's own pages with saved passwords and cards, and password managers on the web. The same list as in Vesper.swift.
pub fn password_page(address: &str) -> bool {
    let low = address.trim().to_lowercase();
    let own = ["about:", "chrome:", "edge:", "brave:", "opera:", "vivaldi:", "arc:", "chromium:"].iter().any(|s| low.starts_with(s));
    let words = ["password", "passkey", "login", "wallet", "payment", "autofill", "privacy", "security"];
    let host = low.split_once("://").map_or("", |(_, rest)| rest.split(['/', '?', '#', ':']).next().unwrap_or(""));
    let hosts = ["passwords.google.com", "vault.bitwarden.com", "vault.bitwarden.eu", "1password.com", "1password.eu", "1password.ca", "lastpass.com", "app.dashlane.com", "pass.proton.me", "app.nordpass.com", "keepersecurity.com", "keepersecurity.eu"];
    (own && words.iter().any(|w| low.contains(w))) || hosts.iter().any(|h| host == *h || host.ends_with(&format!(".{h}")))
}

/// The same for a browser that does not tell the address (Chrome on Linux): its title has to do, in the languages of the menus.
pub fn secret_page(address: Option<&str>, title: &str) -> bool {
    let title = title.to_lowercase();
    match address {
        Some(a) if !a.is_empty() => password_page(a),
        // Edge calls its page of passwords only "Settings"
        _ => PASSWORD_TITLES.iter().any(|w| title.contains(w)) || SETTINGS_TITLES.iter().any(|w| title.starts_with(w)),
    }
}
#[rustfmt::skip]
const SETTINGS_TITLES: &[&str] = &["settings", "einstellungen", "paramètres", "configuración", "impostazioni", "instellingen", "ustawienia", "configurações", "definições", "настройки", "ayarlar", "налаштування", "الإعدادات", "إعدادات"];
#[rustfmt::skip]
const PASSWORD_TITLES: &[&str] = &["password", "passkey", "payment", "passwort", "passwörter", "kennwort", "kennwört", "contraseña", "mot de passe", "mots de passe", "wachtwoord", "haseł", "hasła", "senha", "palavra-passe", "palavras-passe", "парол", "şifre", "parola", "كلمات المرور", "كلمة المرور", "كلمات السر", "bitwarden", "lastpass", "dashlane", "nordpass", "proton pass", "keeper"];

/// What clicks, presses or types in the window in front.
pub fn touches_window(a: &Action) -> bool {
    matches!(a.kind.as_str(), "click" | "click_xy" | "key" | "type" | "menu")
}

/// Why this step needs the user's yes, in words for the question; None = go ahead. `step` is what it will do ("click “Send”").
pub fn step_risk(a: &Action, step: &str, front: &Front, focus: &Focus) -> Option<String> {
    if touches_window(a)
        && guards_privacy(&front.app, &front.window)
    {
        let where_ = if front.window.is_empty() { &front.app } else { &front.window };
        return Some(format!("{step} in {where_}"));
    }
    match a.kind.as_str() {
        "click" => is_risky(step).then(|| step.to_owned()),
        "click_xy" => {
            if step.starts_with("click at ") {
                Some(format!("{step} (this app does not say what is there)"))
            } else if is_risky(step) {
                Some(step.to_owned())
            } else {
                None
            }
        }
        "open_url" => {
            // some links act just by being opened; a search for "delete" does not
            let host = url_host(&a.text)?;
            let search = ["google.", "bing.", "duckduckgo.", "youtube.", "wikipedia."]
                .iter()
                .any(|s| host.contains(s));
            let local = matches!(host.as_str(), "localhost" | "127.0.0.1" | "0.0.0.0" | "::1")
                || host.ends_with(".local")
                || host.starts_with("192.168.")
                || host.starts_with("10.");
            if local || (!search && is_risky(&percent_decode(&a.text))) {
                Some(format!("open {}", prefix_chars(&a.text, 300)))
            } else {
                None
            }
        }
        "menu" => {
            // the first name is the menu itself, and one is called Format
            let names: Vec<&str> = step.split(" > ").collect();
            let first = names.first().copied().unwrap_or("");
            let rest = if names.len() > 1 { names[1..].join(" > ") } else { String::new() };
            let risky = is_risky(&rest) || risky_menu_re().is_match(step) || risky_menu_abroad_re().is_match(step);
            let runs = is_risky_place(front)
                || matches!(first, "choose Script" | "choose Run" | "choose Product" | "choose Debug" | "choose Shell"
                    | "choose Skript" | "choose Betik" | "choose Скрипт" | "choose Skrypt" | "choose Ausführen" | "choose Exécuter" | "choose Ejecutar" | "choose Executar" | "choose Esegui" | "choose Uitvoeren" | "choose Uruchom" | "choose Выполнить" | "choose Запуск" | "choose Çalıştır" | "choose Виконати" | "choose تشغيل");
            if risky || runs || crate::texts::foreign_menus() { Some(step.to_owned()) } else { None }
        }
        "key" => key_risk(&a.text, front, focus),
        "type" => {
            if focus.secret {
                return Some("type into a password field".into());
            }
            let line = plain_text(&a.text).contains('\n');
            if line && (is_risky_place(front) || focus.label.to_lowercase().contains("terminal")) {
                return Some(format!("run this in {}: {}", front.app, prefix_chars(&a.text, 200)));
            }
            // in a browser outside a text field, letters are shortcuts (# deletes in Gmail)
            if !focus.writing && is_browser(&front.app) {
                return Some(format!("press keys on this page, outside a text field: {}", prefix_chars(&a.text, 200)));
            }
            if !focus.writing && is_risky(&focus.label) && (line || a.text.contains(' ')) {
                return Some(format!("press “{}”", focus.label));
            }
            None
        }
        _ => None,
    }
}

/// Vesper itself: its icon and menu, its shortcut, its windows. No target for an agent's task.
pub fn is_vespers(a: &Action, step: &str, front: &Front) -> bool {
    let itself = |s: &str| s.trim().eq_ignore_ascii_case("vesper");
    let key = || parse_key(&a.text);
    match a.kind.as_str() {
        "open_app" => a.text.to_lowercase().contains("vesper"),
        "click" | "click_xy" if itself(step.trim_start_matches("click “").trim_end_matches('”')) => true,
        "key" if key().is_some() && crate::ui::SHORTCUTS.iter().any(|s| parse_key(s) == key()) => true,
        _ => touches_window(a) && itself(&front.app),
    }
}

/// What an agent's task must ask on top of `step_risk`: its words are not the user's, and the agent may be locked in where Vesper is not.
pub fn agent_risk(a: &Action, step: &str, front: &Front, focus: &Focus) -> Option<String> {
    static DOWNLOADS: OnceLock<Regex> = OnceLock::new();
    static PROGRAM: OnceLock<Regex> = OnceLock::new();
    static ADDRESS: OnceLock<Regex> = OnceLock::new();
    static PASTE: OnceLock<Regex> = OnceLock::new();
    let regex = |pattern| Regex::new(pattern).expect("a fixed pattern");
    if !touches_window(a) {
        return None;
    }
    let browser = is_browser(&front.app);
    let runs = is_risky_place(front) || focus.label.to_lowercase().contains("terminal") || is_launcher(front) || is_desktop(front)
        || named(&front.app, &["script editor", "shortcuts", "automator", "powershell ise"]);
    let kind = a.kind.as_str();
    let click = kind.starts_with("click");
    let key = if kind == "key" { parse_key(if plain_text(&a.text).contains('\n') { "return" } else { &a.text }) } else { None };
    // no window tells which folder of the disk it shows, and a mounted one can have any name: opening asks in all of them
    let opens = click || kind == "menu" || matches!(key, Some(("return", _) | ("o", CTRL) | ("down", _)));
    let downloads = || {
        DOWNLOADS.get_or_init(|| regex(r"(?i)download|загруз|завантаж|descarga|télécharg|pobran|pobieran|indir|transferênc|scaricat|تنزيل|تحميل")).is_match(&front.window)
    };
    let program = || {
        PROGRAM.get_or_init(|| regex(r"(?i)\.(exe|msi|msix|bat|cmd|com|ps1|vbs|js|jar|scr|lnk|reg|hta|iso|img|vhdx?|appimage|deb|rpm|run|sh|py|desktop|flatpakref|dmg|pkg)\b|open file")).is_match(step)
    };
    let address = || {
        ADDRESS.get_or_init(|| regex(r"(?i)^\s*(~?/|\\\\|[a-z]:[\\/]|(file|javascript|data|vbscript|shell|about|chrome|edge|brave|opera|vivaldi|view-source|ms-[a-z-]+):|([a-z][a-z0-9+.-]*)://)")).captures(&a.text)
            .is_some_and(|c| !c.get(3).is_some_and(|s| matches!(s.as_str().to_lowercase().as_str(), "http" | "https")))
    };
    // what is on the clipboard is not looked at: it may hold a line break, which is Return outside a text field
    let pastes = (click || kind == "menu") && PASTE.get_or_init(|| regex(r"(?i)\b(paste|einfügen|coller|pegar|incolla|plakken|wklej|colar|yapıştır)\b|встав|لصق|الصق")).is_match(step)
        || matches!(key, Some(("v", f)) if f & (CTRL | SUPER) != 0)
        || (kind == "key" && a.text.to_lowercase().contains("insert"));
    let asks = runs
        || is_settings_app(&front.app)
        || (opens && (is_file_manager(&front.app) || (browser && downloads())))
        || (click && program())
        || (browser && kind == "type" && address())
        || (pastes && !focus.writing);
    let place = if front.app.is_empty() { &front.window } else { &front.app };
    asks.then(|| if place.is_empty() { step.to_owned() } else { format!("{step} in {place}") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_is_asked_more_than_the_owner() {
        let text = focus("TextField", "", true);
        let ask = |kind: &str, words: &str, app: &str, window: &str, f: &Focus| {
            let step = match kind { "click" => format!("click “{words}”"), "key" => format!("press {words}"), "menu" => format!("choose {words}"), _ => format!("{kind} {words}") };
            let (a, at) = (Action::new(kind, words), front(app, window));
            (step_risk(&a, &step, &at, f).is_some(), agent_risk(&a, &step, &at, f).is_some())
        };
        // (the owner is not asked, the agent is)
        for (kind, words, app, window) in [
            ("type", "ls -la", "Terminal", "~"), ("key", "a", "Konsole", "~"), ("click", "Tab 2", "Windows Terminal", "~"),
            ("type", "ls", crate::os::UNKNOWN, ""), ("type", "notepad", "Search", "Search"), ("type", "notepad", "Explorer", "Run"), ("type", "x", "KRunner", ""), ("key", "down", "", ""),
            ("click", "Night light", "Settings", "Display"), ("key", "tab", "Settings", "Display"),
            ("key", "return", "Files", "Downloads"), ("key", "ctrl+o", "File Explorer", "USB"), ("click", "holiday", "Files", "tmp"), ("click", "holiday", "Google Chrome", "Загрузки - Google Chrome"),
            ("click", "setup.exe", "Google Chrome", "A page"), ("type", "file:///tmp/a.html", "Firefox", "New tab"), ("type", "ftp://a.co/x", "Firefox", "New tab"), ("type", "/tmp/a.html", "Firefox", "New tab"),
        ] {
            assert_eq!(ask(kind, words, app, window, &text), (false, true), "{kind} {words} in {app}");
        }
        let elsewhere = focus("List", "", false);
        for (kind, words) in [("key", "ctrl+v"), ("key", "ctrl+shift+v"), ("key", "shift+insert"), ("menu", "Edit > Paste"), ("click", "Einfügen")] {
            assert_eq!(ask(kind, words, "Tool", "x", &elsewhere), (false, true), "{words}");
            assert_eq!(ask(kind, words, "Tool", "x", &text), (false, false), "{words} into a text field");
        }
        // everyday steps ask neither
        for (kind, words, app) in [("type", "hello\nyou", "Notepad"), ("key", "ctrl+a", "Notepad"), ("click", "Bold", "Writer"), ("type", "https://example.org", "Firefox"), ("type", "note: buy milk", "Firefox"), ("open_app", "Terminal", "Files"), ("key", "ctrl+a", "Files")] {
            assert_eq!(ask(kind, words, app, "x", &text), (false, false), "{kind} {words} in {app}");
        }
    }

    #[test]
    fn vesper_is_no_target() {
        let own = |kind: &str, words: &str, app: &str, window: &str| is_vespers(&Action::new(kind, words), &format!("click “{words}”"), &front(app, window));
        assert!(own("open_app", "Vesper", "Files", "") && own("click", "Vesper", "Panel", "") && own("key", "Control + Alt + Space", "Files", "") && own("key", "return", "Vesper", ""));
        assert!(!own("click", "Vesper chapel", "Firefox", "Vesper") && !own("key", "space", "Files", "") && !own("type", "Vesper", "Notepad", "") && !own("key", "?", "Files", ""));
    }

    fn front(app: &str, window: &str) -> Front {
        Front { app: app.into(), window: window.into(), ..Default::default() }
    }

    fn focus(role: &str, label: &str, writing: bool) -> Focus {
        Focus { role: role.into(), label: label.into(), writing, secret: false }
    }

    #[test]
    fn new_words_leave_everyday_ones_alone() {
        for label in ["اشتراك", "الاشتراك الآن", "الرد", "Para aktar", "Удалить", "УДАЛИТЬ", "Купить", "Sil", "اشتر الآن"] {
            assert!(is_risky(label), "{label}");
        }
        for label in ["الاشتراكية", "الردهة", "İçe aktar", "Dışa aktar"] {
            assert!(!is_risky(label), "{label}");
        }
    }

    #[test]
    fn risky_labels_and_invisible_lookalikes() {
        assert!(is_risky("Send message"));
        assert!(is_risky("حذف الكل"));
        assert!(!is_risky("Sender settings"));
        assert!(!is_risky("New note"));

        for word in [
            "Löschen", "Jetzt kaufen", "Nachricht senden", "Supprimer", "Envoyer le message",
            "Eliminar", "Cerrar sesión", "Comprar ahora", "Excluir", "Lixeira", "Invia",
            "Svuota il Cestino", "S’abonner",
        ] {
            assert!(is_risky(word), "{word}");
        }
        for word in [
            "Abbrechen", "Annuler", "Cancelar", "Annulla", "Öffnen", "Ouvrir", "Abrir",
            "Apri", "Speichern", "Donald", "Virgin", "Compare", "Posters",
        ] {
            assert!(!is_risky(word), "{word}");
        }

        // invisible chars, camelCase, snake_case, diacritics, fullwidth, math bold, NFD
        assert!(is_risky("Se\u{200b}nd"));
        assert!(is_risky("deleteAccount"));
        assert!(is_risky("delete_all"));
        assert!(is_risky("PlaceOrder"));
        assert!(!is_risky("Reading list"));
        assert!(!is_risky("Allowance"));
        assert!(is_risky("Payments"));
        assert!(is_risky("حَذْف"));
        assert!(is_risky("De\u{34f}lete"));
        assert!(is_risky("Move to Bin"));
        assert!(!is_risky("All Clear"));
        assert!(!is_risky("Running shoes"));
        assert!(!is_risky("Forward"));
        for label in ["IBAN'ı silin", "SİLİN", "Satın alma işleminizi onaylayın", "Toch sturen", "إلغاء تثبيت التطبيق", "إعادة ضبط كل الإعدادات", "Подтвердите покупку", "Удаление карты", "Blokuj", "Блокувати", "Déconnexion", "Suprimir", "Lascia il gruppo", "Call", "Video call", "Accept", "I agree", "Anrufen", "Zustimmen", "Appeler", "J’accepte", "Llamar", "Videochamada", "Accetta", "Позвонить", "Принять", "Kabul et", "Bellen", "Zadzwoń", "Прийняти", "اتصل", "قبول", "Call Anna", "Video call Mom", "Call +1 555 0100", "Anna anrufen", "Appeler Anna", "Llamar a Ana", "Chiama Anna", "Позвонить Анне", "Bel Anna", "Zadzwoń do Anny", "اتصل بأحمد", "Start free trial", "Upgrade", "Sign", "Leave group", "Passer la commande", "Realizar pedido", "Effettua ordine", "Siparişi tamamla", "إتمام الطلب", "Unterschreiben", "Пригласить", "Заблокировать", "Uitnodigen", "Zaproś znajomych", "Підписати", "Convidar", "SATIN AL", "SİL", "SIFIRLA", "Abo beenden", "Anular suscripción", "Cancelar Assinatura", "Aboneliği Bitir", "Stel alles opnieuw in", "Bloquear este contacto", "Blokuj nadawcę", "Göndereni Engelle", "رد على الكل", "Reimposta password", "Chamada", "Blocca e segnala come indesiderata", "Bloquear e Denunciar Spam"] {
            assert!(is_risky(label), "{label}");
        }
        for label in ["إلغاء تثبيت الملاحظة", "Aktar", "Silindir", "Sair da tela cheia", "Esci da schermo intero", "Blokuj reklamy", "Блокировать рекламу", "Снять выделение", "تجاهل", "إلغاء", "Call log", "Missed calls", "Accept all", "Aceptar", "Ara", "Ligar", "Anrufliste", "Recall", "موافق", "اتصال", "Agreement", "Call history", "Call settings", "Voice call quality", "Calling plans", "Bellevue", "Appel manqué", "Sign in", "Signature", "Invitation", "Blocked contacts", "Reports", "Bookmarks", "Recharger", "İptal et", "Leave", "Upgrade history of Rome", "Signets", "Invitados", "Commentaires", "Widerrufen", "Firma", "Смітник", "Bloquear nota", "Blocca nota", "Zablokuj notatkę", "BİLGİ", "KAPI"] {
            assert!(!is_risky(label), "{label}");
        }
        assert!(is_risky("Ｓｅｎｄ"));
        assert!(is_risky("𝐒𝐞𝐧𝐝"));
        assert!(is_risky("S\u{0435}nd")); // Cyrillic е
        assert!(is_risky("Lo\u{0308}schen"));
        assert!(is_risky("Lo\u{200b}\u{0308}schen"));
        assert!(is_risky("حـذف")); // tatweel
        assert!(parse_key("ctrl++") == Some(("=", CTRL)));
        assert!(parse_key("ctrl+plus") == Some(("=", CTRL)));
        assert!(parse_key("+").is_none());
        assert!(parse_key("ctrl+").is_none());
        assert!(parse_key("hyper+n").is_none());
        assert!(parse_key("banana").is_none());
    }

    #[test]
    fn password_pages() {
        for a in ["chrome://password-manager/passwords", "edge://wallet/passwords", "about:logins", "about:preferences#privacy", "https://my.1password.com/vaults", "https://passwords.google.com/"] {
            assert!(password_page(a), "{a}");
        }
        for a in ["https://example.com/login", "https://not1password.com", "chrome://settings/appearance", "about:blank", ""] {
            assert!(!password_page(a), "{a}");
        }
        for t in ["Google Password Manager - Google Chrome", "Google Passwortmanager - Google Chrome", "مدير كلمات المرور - Google Chrome", "Менеджер паролей – Google Chrome"] {
            assert!(secret_page(None, t) && secret_page(Some(""), t) && !secret_page(Some("https://example.com"), t), "{t}");
        }
        assert!(secret_page(None, "Settings - Profile 1 - Microsoft\u{200b} Edge") && !secret_page(None, "How settings work - Google Chrome"));
    }

    #[test]
    fn settings_privacy_guard() {
        let name = |shown: &str, others: &[&str]| plain_name(shown.into(), others);
        assert_eq!(name("Терминал", &["Terminal", "gnome-terminal"]), "Terminal");
        assert_eq!(name("Einstellungen", &["Settings"]), "Settings");
        assert_eq!(name("Registrierungs-Editor", &["Regedit"]), "Regedit");
        assert_eq!(name("Google Chrome", &["Chrome"]), "Google Chrome");
        assert_eq!(name("Rechner", &["Calculator", "gnome-calculator"]), "Rechner");
        for page in ["Privacy & security > General", "System > Recovery", "Accounts > Your info", "System > For developers", "Datenschutz > Mikrofon"] {
            assert!(guards_privacy("Settings", page), "{page}");
        }
        assert!(!guards_privacy("Settings", "System > Display") && !guards_privacy("Settings", "Personalization > Colors"));
        for page in ["System > Bildschirm", "Personalisierung > Farben", "Система > Дисплей", "Sistema > Pantalla", "النظام > الصوت"] {
            assert!(!guards_privacy("Settings", page), "{page}");
        }
        for page in ["Datenschutz > Bildschirm", "Конфиденциальность > Звук", "System > Wiederherstellung", "Privacy > General", "Konten > System", "System > ", "System", "Система"] {
            assert!(guards_privacy("Settings", page), "{page}");
        }
        assert!(guards_privacy("Settings", "Settings") && guards_privacy("System Settings", "System Settings"));
        assert!(guards_privacy("Settings", "Einstellungen"));
        for page in ["System > Strom und Akku", "Sistem > Güç ve pil", "Система > Питание и батарея", "Anzeigegeräte", "الشاشات", "\u{c9}c\u{ad}rans", "Sou\u{ad}ris et pavé tac\u{ad}tile", "Настройка экранов", "Color Management"] {
            assert!(!guards_privacy("Settings", page), "{page}");
        }
        for page in ["Benutzer", "Online-Konten", "Datenschutz und Sicherheit", "حسابات الإنترنت", "Utilisateurs", "Vie privée et sécurité", "Пользователи", "Kullanıcılar", "Freigabe"] {
            assert!(guards_privacy("Settings", page), "{page}");
        }
        assert!(is_risky_place(&Front { app: "File Explorer".into(), window: "Ausführen".into(), ..Default::default() }));
        assert!(guards_privacy("Settings", "Privacy & Security"));
        assert!(guards_privacy("Settings", "Accounts"));
        assert!(guards_privacy("Settings", "Windows Security"));
        assert!(guards_privacy("Settings", "Reset this PC"));
        assert!(guards_privacy("Settings", "Windows Update"));
        assert!(guards_privacy("Settings", "Updates"));
        assert!(guards_privacy("Settings", "Camera"));
        for (app, page) in [("Cinnamon-settings privacy", "Datenschutz"), ("Cinnamon-settings.py", "System Settings"), ("Xfce4-session-settings", "Session and Startup"),
            ("budgie-control-center", "Budgie Control Center"), ("mate-about-me", "About Unknown"), ("lxqt-admin-user", "User and Group Settings")] {
            assert!(guards_privacy(app, page), "{app}");
        }
        assert!(!guards_privacy("Cinnamon-settings display", "Bildschirm") && !guards_privacy("Xfce4-display-settings", "Display"));
        for (app, page) in [("Control Panel", "User Accounts"), ("Control Panel", "Anmeldeinformationsverwaltung"), ("Netplwiz", "User Accounts"), ("Systempropertiesremote", "System Properties"), ("Systempropertiesperformance", "Performance Options")] {
            assert!(guards_privacy(app, page), "{app}");
        }
        assert!(!guards_privacy("Settings", "النظام > \u{200f}\u{200f}الخلفية"));
        assert!(!guards_privacy("Control Panel", "Sound") && !guards_privacy("File Explorer", "User Accounts"));
        assert!(guards_privacy("Settings", "صفحة جديدة"));
        assert!(guards_privacy("Settings", ""));
        assert!(guards_privacy("System Settings", "Privacy — System Settings"));
        assert!(guards_privacy("Windows Security", "Virus & threat protection"));

        assert!(!guards_privacy("Settings", "Appearance"));
        assert!(!guards_privacy("Settings", "Sound"));
        assert!(!guards_privacy("Settings", "Display"));
        assert!(!guards_privacy("Settings", "Wi-Fi"));
        assert!(!guards_privacy("Settings", "Bluetooth"));
        assert!(!guards_privacy("Settings", "Battery"));
        assert!(!guards_privacy("System Settings", "Display — System Settings"));
        assert!(!guards_privacy("Notepad", "Privacy & Security"));
    }

    #[test]
    fn key_sends_and_key_risks() {
        assert!(key_sends(" Return ", "WhatsApp", ""));
        assert!(key_sends("ctrl + enter", "Outlook", ""));
        assert!(key_sends("ctrl+return", "Thunderbird", ""));
        assert!(!key_sends("shift+return", "Slack", ""));
        assert!(key_sends("return", "WhatsApp", ""));
        assert!(key_sends("Return", "Google Chrome", "WhatsApp Web"));
        assert!(!key_sends("return", "Google Chrome", "YouTube"));
        assert!(!key_sends("tab", "Slack", ""));
        assert!(!key_sends("return", "Google Chrome", "Signal processing"));
        for (shown, other) in [("Unterhaltungen", "Chats"), ("Smartphone-Link", "PhoneExperienceHost"), ("Сообщения", "Messages"), ("微信", "Weixin")] {
            assert!(key_sends("return", &plain_name(shown.into(), &[other]), ""), "{shown}");
        }
        assert!(!key_sends("return", "Online Banking", "") && !key_sends("return", "Google Chrome", "Chats in Rome") && !key_sends("return", "Wireshark", ""));

        let text = focus("TextArea", "", true);
        let edit = focus("edit", "", true);
        let list = focus("list item", "", false);

        // file manager delete & shift+delete
        assert!(key_risk("delete", &front("File Explorer", ""), &list).is_some());
        assert!(key_risk("shift+delete", &front("File Explorer", ""), &text).is_some());
        assert!(key_risk("delete", &front("Files", ""), &list).is_some());
        assert!(key_risk("shift+delete", &front("Dolphin", ""), &text).is_some());
        assert!(key_risk("delete", &front("Outlook", ""), &list).is_some());
        assert!(key_risk("delete", &front("Notepad", ""), &edit).is_none());
        assert!(key_risk("ctrl+c", &front("File Explorer", ""), &list).is_none());

        // alt+f4 and ctrl+w behave like cmd+q / cmd+w: allowed in normal apps, alt+f4 asks on desktop
        assert!(key_risk("ctrl+w", &front("Google Chrome", ""), &list).is_none());
        assert!(key_risk("alt+f4", &front("Notepad", ""), &edit).is_none());
        assert!(key_risk("alt+f4", &front("Desktop", ""), &list).is_some());
        assert!(key_risk("alt+f4", &front("File Explorer", "Program Manager"), &list).is_some());

        // terminals & risky places
        for app in [
            "Windows Terminal", "PowerShell", "Command Prompt", "cmd.exe", "WSL", "Git Bash",
            "Konsole", "gnome-terminal", "Ptyxis", "Console", "xterm", "Tilix", "Alacritty",
            "Kitty", "WezTerm", "Ghostty", "Xfce Terminal", "Terminator", "Registry Editor",
            "regedit", "Task Manager", "GParted", "Software Updater",
        ] {
            assert!(key_risk("return", &front(app, ""), &text).is_some(), "{app}");
            assert!(key_risk("ctrl+j", &front(app, ""), &text).is_some(), "ctrl+j in {app}");
        }
        assert!(key_risk("return", &front("Microsoft Management Console", "Services"), &list).is_some());
        assert!(key_risk("return", &front("Microsoft Management Console", "Local Group Policy Editor"), &list).is_some());
        assert!(key_risk("return", &front("Microsoft Management Console", "Disk Management"), &list).is_some());
        assert!(key_risk("return", &front("File Explorer", "Run"), &edit).is_some());
        assert!(key_risk("win+r", &front("Notepad", ""), &edit).is_some());
        assert!(key_risk("super+r", &front("Text Editor", ""), &edit).is_some());
        assert!(key_risk("return", &front("Notepad", ""), &edit).is_none());
        assert!(key_risk("\n", &front("Windows Terminal", ""), &text).is_some());
        assert!(key_risk("return", &front("Code", ""), &focus("edit", "Terminal 1, bash", true)).is_some());

        // browser, buttons, mail, log out, launchers
        assert!(key_risk("space", &front("Google Chrome", ""), &focus("button", "Pay now", false)).is_some());
        assert!(key_risk(" ", &front("Google Chrome", ""), &focus("button", "Pay now", false)).is_some());
        assert!(key_risk("space", &front("Google Chrome", ""), &text).is_none());
        assert!(key_risk("alt+s", &front("Outlook", ""), &text).is_some());
        assert!(key_risk("ctrl+shift+return", &front("Thunderbird", ""), &text).is_some());
        assert!(key_risk("ctrl+shift+alt+q", &front("File Explorer", ""), &list).is_some());
        assert!(key_risk("ctrl+alt+delete", &front("Notepad", ""), &edit).is_some());
        assert!(key_risk("#", &front("Google Chrome", "Inbox"), &list).is_some());
        assert!(key_risk("Shift + 3", &front("Google Chrome", "Inbox"), &list).is_some());
        assert!(key_risk("return", &front("Google Chrome", "New post"), &text).is_some());
        assert!(key_risk("return", &front("Google Chrome", "Google"), &focus("ComboBox", "", true)).is_none());
        assert!(key_risk("return", &front("Google Chrome", "Payment"), &edit).is_some());
        assert!(key_risk("return", &front("PowerToys Run", ""), &edit).is_some());
        assert!(key_risk("return", &front("KRunner", ""), &edit).is_some());
        assert!(key_risk("return", &front("Archive Utility", ""), &text).is_none());
    }

    #[test]
    fn step_risks_and_plain_text() {
        assert_eq!(plain_text("a\r\nb\rc\u{2028}d\u{3}\u{8}\u{7f}\te 👩‍👩‍👧 مرحبا"), "a\nb\nc\nd\te 👩‍👩‍👧 مرحبا");

        let click = Action::new("click", "");
        assert_eq!(step_risk(&click, "click “Delete all”", &front("Notepad", ""), &Focus::default()).as_deref(), Some("click “Delete all”"));
        assert!(step_risk(&click, "click “Bold”", &front("Notepad", ""), &Focus::default()).is_none());
        assert!(step_risk(&click, "click “Bold”", &front("Settings", "Privacy & Security"), &Focus::default()).is_some());

        let xy = Action::new("click_xy", "");
        assert!(step_risk(&xy, "click at 5, 6", &front("Figma", ""), &Focus::default()).is_some());
        assert!(step_risk(&xy, "click “Bold”", &front("Figma", ""), &Focus::default()).is_none());

        let pick = Action::new("menu", "");
        assert!(step_risk(&pick, "choose Format > Wrap to Page", &front("Notepad", ""), &Focus::default()).is_none());
        assert!(step_risk(&pick, "choose File > Move to Trash", &front("Files", ""), &Focus::default()).is_some());
        for item in [
            "choose Chrome > Clear History…",
            "choose File > Share > Mail",
            "choose Edit > AutoFill > Passwords…",
            "choose File > Print",
            "choose Notepad > Services > Run",
        ] {
            assert!(step_risk(&pick, item, &front("Google Chrome", ""), &Focus::default()).is_some(), "{item}");
        }
        for item in ["Datei > Teilen > Mail", "Fichier > Partager", "Archivo > Importar…", "Arquivo > Fechar Todas", "File > Stampa", "Файл > Поделиться", "Dosya > İçe Aktar…", "Archief > Deel", "Plik > Udostępnij", "Файл > Імпортувати…", "ملف > مشاركة", "Ausführen > Test", "Datei > Alle schließen", "Aide > Rechercher les mises à jour…", "Справка > Проверить обновления", "Dosya > Yazdır"] {
            assert!(step_risk(&pick, &format!("choose {item}"), &front("LibreOffice", ""), &Focus::default()).is_some(), "{item}");
        }
        for item in ["Datei > Drucken…", "Bearbeiten > Kopieren", "Ansicht > Aktualisieren", "Édition > Rétablir", "Edición > Deshacer", "Exibir > Atualizar", "Vista > Ingrandisci", "Вид > Обновить", "Вид > Перезагрузить", "Git > Geri Dön", "Görünüm > Yeniden Yükle", "Wijzig > Herstel", "Edycja > Przywróć", "Вигляд > Оновити", "عرض > تحديث", "Archief > Bewaar"] {
            assert!(step_risk(&pick, &format!("choose {item}"), &front("LibreOffice", ""), &Focus::default()).is_none(), "{item}");
        }
        assert!(step_risk(&pick, "choose File > Print…", &front("Google Chrome", ""), &Focus::default()).is_none());
        assert!(step_risk(&pick, "choose View > as List", &front("Files", ""), &Focus::default()).is_none());
        assert!(step_risk(&pick, "choose Edit > Paste", &front("Windows Terminal", ""), &Focus::default()).is_some());
        assert!(step_risk(&pick, "choose Script > Tidy", &front("Notepad", ""), &Focus::default()).is_some());

        assert!(step_risk(&Action::new("type", "ls\n"), "", &front("Windows Terminal", ""), &Focus::default()).is_some());
        assert!(step_risk(&Action::new("type", "ls"), "", &front("Windows Terminal", ""), &Focus::default()).is_none());
        assert!(step_risk(&Action::new("type", "j"), "", &front("Google Chrome", ""), &focus("document", "", false)).is_some());
        assert!(step_risk(&Action::new("type", "hello"), "", &front("Google Chrome", ""), &focus("edit", "", true)).is_none());

        assert!(step_risk(&Action::new("open_url", "https://x.com/unsubscribe?confirm=1"), "", &front("Google Chrome", ""), &Focus::default()).is_some());
        assert!(step_risk(&Action::new("open_url", "http://localhost:3000/x"), "", &front("Google Chrome", ""), &Focus::default()).is_some());
        assert!(step_risk(&Action::new("open_url", "https://www.google.com/search?q=delete+files"), "", &front("Google Chrome", ""), &Focus::default()).is_none());
        assert!(step_risk(&Action::new("open_url", "https://en.wikipedia.org/wiki/Cairn"), "", &front("Google Chrome", ""), &Focus::default()).is_none());
    }
}
