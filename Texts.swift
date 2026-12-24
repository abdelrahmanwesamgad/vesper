// Vesper's own words in other languages: texts/<language>.json, by the English text. What is missing there stays English.
// Translated only on the way to the screen: the AI, the log and the safety rules see English.
import Foundation
import Speech

enum Texts {
    /// Language, and how Apple's recognizer calls it.
    static let languages = [("en", "en-US"), ("ar", "ar-SA"), ("de", "de-DE"), ("es", "es-ES"), ("fr", "fr-FR"), ("it", "it-IT"), ("nl", "nl-NL"), ("pl", "pl-PL"), ("pt", "pt-BR"), ("ru", "ru-RU"), ("tr", "tr-TR"), ("uk", "uk-UA")]
    private static let tables: [String: [String: String]] = Dictionary(uniqueKeysWithValues: languages.map { l in
        let file = Bundle.main.url(forResource: l.0, withExtension: "json", subdirectory: "texts")
        return (l.0, file.flatMap { try? JSONDecoder().decode([String: String].self, from: Data(contentsOf: $0)) } ?? [:])
    })
    /// Patterns first that say most, so that the best one is found first.
    private static let patterns = tables.mapValues { t in t.filter { $0.key.contains("{}") }.sorted { ($0.key.count, $0.key) > ($1.key.count, $1.key) } }

    /// Keeps the language from the first start on. Who has used Vesper before was heard in English, and still is.
    static func remember() {
        guard UserDefaults.standard.string(forKey: "locale") == nil else { return }
        let used = UserDefaults.standard.persistentDomain(forName: Bundle.main.bundleIdentifier ?? "") ?? [:]
        UserDefaults.standard.set(used.isEmpty ? locale : "en-US", forKey: "locale")
    }
    /// What the user speaks: chosen in Settings, else the language of the Mac if Vesper has it, else English.
    static var locale: String {
        if let chosen = UserDefaults.standard.string(forKey: "locale") { return chosen }
        let mac = short(Locale.preferredLanguages.first ?? "en")
        return languages.first { $0.0 == mac }?.1 ?? "en-US"
    }
    static var language: String { short(locale) }
    private static func short(_ id: String) -> String { String(id.prefix { $0 != "-" && $0 != "_" }) }
    static func name(_ id: String) -> String { Locale(identifier: id).localizedString(forIdentifier: id).map { $0.prefix(1).uppercased() + $0.dropFirst() } ?? id }
    /// The other languages Apple's recognizer knows; Vesper's own words are English there.
    static let others = SFSpeechRecognizer.supportedLocales().map { $0.identifier.replacingOccurrences(of: "_", with: "-") }.filter { id in !languages.contains { $0.1 == id } }.sorted { name($0) < name($1) }

    /// What stands where the pattern has {}.
    private static func holes(_ pattern: String, _ text: String) -> [String]? {
        let parts = pattern.components(separatedBy: "{}")
        guard text.count >= pattern.count - 2 * (parts.count - 1), text.hasPrefix(parts[0]), text.hasSuffix(parts.last!) else { return nil }
        var rest = text.dropFirst(parts[0].count).dropLast(parts.last!.count), found: [String] = []
        for part in parts.dropFirst().dropLast() {
            guard let at = rest.range(of: part) else { return nil }
            found.append(String(rest[..<at.lowerBound])); rest = rest[at.upperBound...]
        }
        return found + [String(rest)]
    }
    static func translate(_ language: String, _ text: String) -> String {
        guard language != "en", let table = tables[language] else { return text }
        // a question: what the AI says stays, the step after it is Vesper's
        if let step = text.range(of: "\n\nNext step: ") {
            return text[..<step.lowerBound] + "\n\n" + (table["Next step: {}"] ?? "{}").replacingOccurrences(of: "{}", with: translate(language, String(text[step.upperBound...])))
        }
        if let there = table[text] { return there }
        for (pattern, there) in patterns[language]! {
            guard let found = holes(pattern, text) else { continue }
            // these hold another sentence of Vesper's; everything else in a hole is a name or a word from the screen
            let own = ["I couldn't do that: {}.", "{} (this app does not say what is there)"].contains(pattern)
            let parts = there.components(separatedBy: "{}")
            return parts.enumerated().map { n, part in n == 0 ? part : (n <= found.count ? own ? translate(language, found[n - 1]) : found[n - 1] : "") + part }.joined()
        }
        return text
    }
    /// Words people say: "#stop", "#polite" or "#bye".
    static func said(_ what: String, _ language: String = Texts.language) -> [String] { (tables[language]?[what] ?? "").components(separatedBy: "|").filter { !$0.isEmpty }.map(plain) }
    /// Without what a recognizer writes one way or another: hamza, and the dot that a small Turkish İ keeps.
    static func plain(_ s: String) -> String { plainArabic(s).replacingOccurrences(of: "\u{307}", with: "", options: .literal) }
}
func tr(_ text: String) -> String { Texts.translate(Texts.language, text) }

/// Vesper's own answers in the language of the command. What the AI says is left alone.
func inLanguage(of command: String, _ reply: String) -> String {
    let own = ["Done.", "Stopped.", "Cancelled."].contains(reply) || ["I ", "Moved, ", "macOS is "].contains { reply.hasPrefix($0) }
    return own ? Texts.translate(isArabic(command) ? "ar" : Texts.language, reply) : reply
}
/// "ok danke tschüss vesper": nothing but polite words and a goodbye at the end.
func goodbyeHere(_ words: String) -> Bool {
    let polite = Texts.said("#polite") + ["vesper"], bye = Texts.said("#bye")
    var rest = Texts.plain(words)
    if rest.hasSuffix(" vesper") { rest = String(rest.dropLast(7)) }
    while !bye.contains(rest) {
        guard let word = polite.first(where: { rest.hasPrefix($0 + " ") }) else { return false }
        rest = String(rest.dropFirst(word.count + 1))
    }
    return true
}
/// Only a word like "stop", said while Vesper works. English and Arabic count in every language.
func isStop(_ text: String, _ language: String = Texts.language) -> Bool {
    let said = Texts.plain(spokenWords(text).joined(separator: " "))
    return [language, "en", "ar"].contains { Texts.said("#stop", $0).contains(said) }
}

/// "ja, doe maar" is two of them in a row; one word that is none of them, and it is no answer.
func only(_ words: String, _ list: [String]) -> Bool {
    list.contains { words == $0 || (words.hasPrefix($0 + " ") && only(String(words.dropFirst($0.count + 1)), list)) }
}
/// "yes" or "no" to a question and nothing else. A yes counts only in the language Vesper hears: in another one it would be something misheard.
/// No "of course" in the lists: "claro que no" and "natürlich nicht" begin with it.
func answerIn(_ text: String) -> Bool? {
    let said = Texts.plain(spokenWords(text).filter { $0 != "vesper" }.joined(separator: " "))
    if [Texts.language, "en", "ar"].contains(where: { only(said, Texts.said("#no", $0)) }) { return false }
    return only(said, Texts.said("#yes")) ? true : nil
}

func textsSelftest() {
    precondition(answerIn("No, thanks.") == false && answerIn("Don’t do it!") == false)
    for (l, yes, not) in [("en", "yes do it", "yes no"), ("nl", "ja doe maar", "ja doe maar niet"), ("it", "sì fallo", "sì ma no"), ("ru", "да давай", "давай не надо"), ("de", "ja mach das", "ja mach das nicht"), ("ar", "نعم نفذ", "نعم لا")] {
        precondition(only(Texts.plain(yes), Texts.said("#yes", l)) && !only(Texts.plain(yes), Texts.said("#no", l)) && !only(Texts.plain(not), Texts.said("#yes", l)), l)
    }
    for l in ["en", "es", "de", "fr", "it", "ru"] { precondition(["sure", "claro", "natürlich", "bien sûr", "certo", "конечно"].allSatisfy { !only($0, Texts.said("#yes", l)) }) }
    precondition(answerIn("No!") == false && answerIn("Vesper, stop.") == false && answerIn("yesterday") == nil && answerIn("no problem, yes") == nil && answerIn("") == nil)
    precondition(Texts.languages.allSatisfy { Set(Texts.said("#yes", $0.0)).isDisjoint(with: Texts.said("#no", $0.0) + Texts.said("#no", "en") + Texts.said("#no", "ar")) })
    for (language, said) in [("de", "Stopp!"), ("es", "Déjalo"), ("fr", "Arrête-toi !"), ("it", "Basta."), ("pt", "Pare!"), ("ru", "Хватит"), ("tr", "İptal et"), ("nl", "Hou op!"), ("pl", "Przestań!"), ("uk", "Зупинись"), ("de", "stop"), ("en", "Cancel"), ("de", "إلغاء")] { precondition(isStop(said, language), said) }
    precondition(["para la música", "no", "stop the music", ""].allSatisfy { !isStop($0, "es") })
    precondition(["اشتراك", "الاشتراك الآن", "الرد", "Para aktar", "Удалить", "УДАЛИТЬ", "Sil", "اشتر الآن", "Verwijderen", "Wyślij", "Usuń konto", "Видалити", "Надіслати"].allSatisfy { isRisky($0) })
    precondition(["الاشتراكية", "الردهة", "İçe aktar", "Dışa aktar", "Annuleren", "Zapisz", "Anuluj", "Зберегти", "Скасувати"].allSatisfy { !isRisky($0) })
    precondition(["IBAN'ı silin", "SİLİN", "Satın alma işleminizi onaylayın", "Toch sturen", "إلغاء تثبيت التطبيق", "إعادة ضبط كل الإعدادات", "Подтвердите покупку", "Удаление карты", "Blokuj", "Блокувати", "Déconnexion", "Suprimir", "Lascia il gruppo", "Call", "Video call", "Accept", "I agree", "Anrufen", "Zustimmen", "Appeler", "J’accepte", "Llamar", "Videochamada", "Accetta", "Позвонить", "Принять", "Kabul et", "Bellen", "Zadzwoń", "Прийняти", "اتصل", "قبول", "Call Anna", "Video call Mom", "Call +1 555 0100", "Anna anrufen", "Appeler Anna", "Llamar a Ana", "Chiama Anna", "Позвонить Анне", "Bel Anna", "Zadzwoń do Anny", "اتصل بأحمد", "Start free trial", "Upgrade", "Sign", "Leave group", "Passer la commande", "Realizar pedido", "Effettua ordine", "Siparişi tamamla", "إتمام الطلب", "Unterschreiben", "Пригласить", "Заблокировать", "Uitnodigen", "Zaproś znajomych", "Підписати", "Convidar", "SATIN AL", "SİL", "SIFIRLA", "Abo beenden", "Anular suscripción", "Cancelar Assinatura", "Aboneliği Bitir", "Stel alles opnieuw in", "Bloquear este contacto", "Blokuj nadawcę", "Göndereni Engelle", "رد على الكل", "Reimposta password", "Chamada", "Blocca e segnala come indesiderata", "Bloquear e Denunciar Spam"].allSatisfy { isRisky($0) })
    precondition(["إلغاء تثبيت الملاحظة", "Aktar", "Silindir", "Sair da tela cheia", "Esci da schermo intero", "Blokuj reklamy", "Блокировать рекламу", "Снять выделение", "تجاهل", "إلغاء", "Call log", "Missed calls", "Accept all", "Aceptar", "Ara", "Ligar", "Anrufliste", "Recall", "موافق", "اتصال", "Agreement", "Call history", "Call settings", "Voice call quality", "Calling plans", "Bellevue", "Appel manqué", "Sign in", "Signature", "Invitation", "Blocked contacts", "Reports", "Bookmarks", "Recharger", "İptal et", "Leave", "Upgrade history of Rome", "Signets", "Invitados", "Commentaires", "Widerrufen", "Firma", "Смітник", "Bloquear nota", "Blocca nota", "Zablokuj notatkę", "BİLGİ", "KAPI"].allSatisfy { !isRisky($0) })
    let keys = ["Stopped.", "Allow", "Cancel", "Vesper wants to:", "delete the selection in {}"]
    for (language, _) in Texts.languages where language != "en" {
        precondition(keys.allSatisfy { Texts.translate(language, $0) != $0 }, language)
        precondition(Texts.translate(language, "delete the selection in Finder").contains("Finder"), language)
        precondition(Texts.translate(language, "click “Cancel”").contains("Cancel"), "a button keeps its own name")
        precondition(!Texts.translate(language, "I couldn't do that: no window in front.").contains("window in front"), language)
    }
    let asked = Texts.translate("de", "open Anna's chat and delete it\n\nNext step: click “Cancel”")
    precondition(asked.hasPrefix("open Anna's chat and delete it\n\nN") && !asked.contains("click"), asked)
    precondition(inLanguage(of: "ارجع", "Cancel") == "Cancel", "a word the AI says is left alone")
    precondition(Texts.translate("de", "Der Mond ist rund.") == "Der Mond ist rund." && Texts.translate("ja", "Allow") == "Allow")
    precondition(inLanguage(of: "ارجع", "Cancelled.") == "تم الإلغاء." && inLanguage(of: "ارجع", "x y") == "x y")
}
