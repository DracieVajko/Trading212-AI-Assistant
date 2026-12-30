//! Interface language. English text is the key, so a missing translation falls
//! back to readable English; a test renders every page in Slovak and fails when
//! a text is missing from the table.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static SLOVAK: AtomicBool = AtomicBool::new(false);

/// `en`, `sk` or `system` (Slovak when the system language is Slovak).
pub fn select(choice: &str) {
    let slovak = match choice {
        "sk" => true,
        "en" => false,
        _ => system_is_slovak(),
    };
    SLOVAK.store(slovak, Ordering::Relaxed);
}

#[cfg(windows)]
fn system_is_slovak() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // Low ten bits are the primary language; 0x1b is LANG_SLOVAK.
    unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x1b }
}

#[cfg(not(windows))]
fn system_is_slovak() -> bool {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()))
        .is_some_and(|value| value.starts_with("sk"))
}

/// Texts asked for but not found, collected only in tests.
#[cfg(test)]
pub static MISSING: std::sync::Mutex<std::collections::BTreeSet<String>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Translate `text`, or return it unchanged.
pub fn tr(text: &str) -> &str {
    if !SLOVAK.load(Ordering::Relaxed) {
        return text;
    }
    static TABLE: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    let found = TABLE
        .get_or_init(|| SK.iter().copied().collect())
        .get(text)
        .copied();
    #[cfg(test)]
    if found.is_none() {
        MISSING.lock().unwrap().insert(text.to_string());
    }
    found.unwrap_or(text)
}

/// Translate a template and fill its `{}` places in order.
pub fn trf(template: &str, values: &[&str]) -> String {
    let mut parts = tr(template).split("{}");
    let mut out = parts.next().unwrap_or("").to_string();
    for (part, value) in parts.zip(values) {
        out.push_str(value);
        out.push_str(part);
    }
    out
}

const SK: &[(&str, &str)] = &[
    (
        "Recommended for market hours",
        "Odporúčané podľa obchodných hodín",
    ),
    (
        "US times shift by an hour for a few weeks around DST changes (US and EU switch on different dates).",
        "Časy pre USA sa na pár týždňov okolo zmien letného času posunú o hodinu (USA a EÚ menia čas v iných dátumoch).",
    ),
    (
        "local time (Europe/Bratislava); click Add to schedule",
        "lokálny čas (Europe/Bratislava); kliknite na Pridať",
    ),
    ("Risk warning", "Varovanie pred rizikom"),
    (
        "Personal research tool, not investment advice. Trading can lose real money. Live orders, automation, bad data, fees/FX and bugs can cause unintended losses. You are responsible for every setting and order. No warranty, no liability for damages (see docs/DISCLAIMER.md).",
        "Osobný výskumný nástroj, nie investičné poradenstvo. Obchodovanie môže spôsobiť stratu skutočných peňazí. Ostré príkazy, automatizácia, zlé dáta, poplatky/FX a chyby môžu spôsobiť nechcené straty. Za každé nastavenie a príkaz zodpovedáte vy. Bez záruky a bez zodpovednosti za škody (pozri docs/DISCLAIMER.md).",
    ),
    ("I understand", "Rozumiem"),
    ("Hide warnings", "Skryť varovania"),
    (
        "You can re-enable in App > Risks & manual.",
        "Môžete to znova zapnúť v Aplikácia > Riziká a manuál.",
    ),
    ("Risks & manual", "Riziká a manuál"),
    (
        "Read before enabling live trading or automation",
        "Prečítajte si pred zapnutím ostrého obchodovania alebo automatizácie",
    ),
    ("Hide disclaimer banners", "Skryť varovné bannery"),
    (
        "Hides warning banners (this page stays available). You remain responsible for all trades.",
        "Skryje varovné bannery (táto stránka zostane dostupná). Za obchody stále zodpovedáte vy.",
    ),
    ("Show warnings again", "Znova zobraziť varovania"),
    (
        "Not investment advice. Reports, signals, AI text and plans can be wrong.",
        "Nie je to investičné poradenstvo. Reporty, signály, AI texty a plány môžu byť chybné.",
    ),
    (
        "Trading can lose real money. Live orders are hazardous (bugs, bad data, slippage, fees/FX, outages).",
        "Obchodovanie môže spôsobiť stratu skutočných peňazí. Ostré príkazy sú rizikové (chyby, zlé dáta, sklz, poplatky/FX, výpadky).",
    ),
    (
        "Backtests/simulations do not predict future results.",
        "Backtesty a simulácie nepredpovedajú budúce výsledky.",
    ),
    (
        "You are responsible for settings, caps, keys and every order. No warranty; no liability for losses (LICENSE, docs/DISCLAIMER.md).",
        "Za nastavenia, limity, kľúče a každý príkaz zodpovedáte vy. Bez záruky; bez zodpovednosti za straty (LICENSE, docs/DISCLAIMER.md).",
    ),
    ("Disclaimer: {}", "Vyhlásenie: {}"),
    ("Manual: {}", "Manuál: {}"),
    ("Last day-trader runs", "Posledné day-trader behy"),
    ("No run saved yet.", "Zatiaľ nie je uložený žiadny beh."),
    ("demo / live", "demo / ostré"),
    ("LLM services", "LLM služby"),
    ("LM Studio (local)", "LM Studio (lokálne)"),
    ("Unsloth (local)", "Unsloth (lokálne)"),
    ("Ollama (local)", "Ollama (lokálne)"),
    ("Custom OpenAI", "Vlastný OpenAI"),
    ("enable/disable each service and set its model", "zapni/vypni každú službu a nastav model"),
    ("model", "model"),
    ("Turn on the services you want. For API runs the stage model names must match the provider's model ids.", "Zapni služby, ktoré chceš. Pri API behoch musia názvy modelov zodpovedať modelom poskytovateľa."),
    ("Symbol strategies", "Stratégie symbolov"),
    ("per-symbol aggressiveness / horizon / news / short", "agresivita / horizont / správy / short podľa symbolu"),
    ("Aggressiveness", "Agresivita"),
    ("Short term", "Krátkodobé"),
    ("Long term", "Dlhodobé"),
    ("React to news", "Reagovať na správy"),
    ("Allow short (manual)", "Povoliť short (manuálne)"),
    ("Manual override", "Manuálny override"),
    ("Min net profit to sell", "Min. čistý zisk na predaj"),
    ("Add symbol", "Pridať symbol"),
    (
        "Higher aggressiveness = react to smaller moves (higher risk). Short requires broker support; spot sells remain protected by the fee/profit buffer.",
        "Vyššia agresivita = reakcia na menšie pohyby (vyššie riziko). Short vyžaduje podporu brokera; spot predaje chráni buffer poplatkov/zisku.",
    ),
    ("Don't sell below net profit", "Nepredávať pod čistým ziskom"),
    (
        "Blocks sells when estimated profit after FX/fees is below this (0 = off)",
        "Blokuje predaj, keď odhadovaný zisk po FX/poplatkoch je pod touto hodnotou (0 = vypnuté)",
    ),
    // Pages
    ("Dashboard", "Prehľad"),
    ("Portfolio", "Portfólio"),
    ("Reports", "Správy"),
    ("News", "Novinky"),
    ("Schedule", "Plán"),
    ("Tools", "Nástroje"),
    ("Settings", "Nastavenia"),
    ("App", "Aplikácia"),
    ("Your money and what the app is doing", "Tvoje peniaze a čo appka práve robí"),
    ("Value over time and open positions", "Vývoj hodnoty a otvorené pozície"),
    ("Everything the analysis has written", "Všetko, čo analýza napísala"),
    ("Headlines used in the latest analysis", "Titulky použité v poslednej analýze"),
    ("When the analysis runs by itself", "Kedy sa analýza spúšťa sama"),
    ("Rules, training data and price history", "Pravidlá, tréningové dáta a história cien"),
    ("Orders, analysis, watchlist and keys", "Objednávky, analýza, sledované tituly a kľúče"),
    ("Appearance, updates, startup and files", "Vzhľad, aktualizácie, spúšťanie a súbory"),
    // Header and status
    ("Run analysis", "Spustiť analýzu"),
    ("Reads your account and writes a new report. It never places orders.", "Načíta účet a napíše novú správu. Nikdy nezadáva objednávky."),
    ("Load the newest data", "Načítať najnovšie dáta"),
    ("Hide this message", "Skryť správu"),
    ("Up to date", "Aktuálne"),
    ("Analysing", "Analyzujem"),
    ("Installing", "Inštalujem"),
    ("Working", "Pracujem"),
    ("{}: done", "{}: hotovo"),
    ("{}: failed, see Tools", "{}: nepodarilo sa, podrobnosti sú v Nástrojoch"),
    ("Installation", "Inštalácia"),
    ("Working…", "Pracujem…"),
    ("Automatic runs are on", "Automatika je zapnutá"),
    ("Automatic runs are off", "Automatika je vypnutá"),
    ("Start them on the Schedule page", "Zapneš ju na stránke Plán"),
    ("Unsaved changes", "Neuložené zmeny"),
    ("Save", "Uložiť"),
    ("Discard", "Zahodiť"),
    // Watchdog status messages (spawn_watchdog)
    ("watchdog ensure launched", "watchdog ensure spustený"),
    ("watchdog start launched", "watchdog start spustený"),
    ("watchdog stop launched", "watchdog stop spustený"),
    // Dashboard
    ("Live account", "Živý účet"),
    ("Demo account", "Demo účet"),
    ("since {}", "od {}"),
    ("last report {}", "posledná správa {}"),
    ("No report yet", "Zatiaľ žiadna správa"),
    ("Next automatic run", "Najbližšie spustenie"),
    ("Off", "Vypnuté"),
    ("On", "Zapnuté"),
    ("Automatic runs are stopped", "Automatické spúšťanie stojí"),
    ("Automatic orders", "Automatické objednávky"),
    ("Real money", "Skutočné peniaze"),
    ("Demo only", "Len demo"),
    ("The app only analyses", "Appka iba analyzuje"),
    ("up to {} per order, {} a day", "do {} na objednávku, {} denne"),
    ("Choose panels", "Vybrať panely"),
    ("Reset layout", "Obnoviť rozloženie"),
    ("Drag a panel by its handle to change the order.", "Poradie zmeníš potiahnutím panela za úchyt."),
    ("Hide this panel", "Skryť panel"),
    ("Portfolio value", "Hodnota portfólia"),
    ("Largest positions", "Najväčšie pozície"),
    ("Latest summary", "Posledné zhrnutie"),
    ("Automatic runs", "Automatické spúšťanie"),
    ("Order limits", "Limity objednávok"),
    ("Reports per day", "Správy po dňoch"),
    ("Automatic run log", "Záznam automatiky"),
    ("Unknown panel.", "Neznámy panel."),
    ("Show all positions", "Všetky pozície"),
    ("Change limits", "Zmeniť limity"),
    ("Largest buy order", "Najväčší nákup"),
    ("Largest sell order", "Najväčší predaj"),
    ("Orders per day", "Objednávok za deň"),
    ("Live account (real money)", "Živý účet (skutočné peniaze)"),
    ("Trade without account limits", "Obchodovať bez limitov účtu"),
    ("no limit", "bez limitu"),
    ("Running", "Beží"),
    ("Stopped", "Stojí"),
    ("Start", "Spustiť"),
    ("Stop", "Zastaviť"),
    ("Edit schedule", "Upraviť plán"),
    ("Next run", "Najbližšie"),
    ("Times", "Časy"),
    ("Command", "Príkaz"),
    ("No report yet. Press Run analysis to create one.", "Zatiaľ žiadna správa. Vytvoríš ju tlačidlom Spustiť analýzu."),
    ("Open in Reports", "Otvoriť v Správach"),
    // Portfolio
    ("Positions", "Pozície"),
    ("{} open, from the latest report", "otvorené: {}, podľa poslednej správy"),
    ("History", "História"),
    ("account value in each report", "hodnota účtu v každej správe"),
    ("Time", "Čas"),
    ("Live", "Živý"),
    ("Demo", "Demo"),
    ("Position", "Pozícia"),
    ("Value", "Hodnota"),
    ("Profit / loss", "Zisk / strata"),
    ("Share", "Podiel"),
    ("Signal", "Signál"),
    ("No positions yet. They appear after the first analysis with a connected broker.", "Zatiaľ žiadne pozície. Objavia sa po prvej analýze s pripojeným brokerom."),
    ("History is saved only from {} ({} points). Longer ranges show the same because older snapshots do not exist yet. Keep daily runs enabled to build history.", "História je uložená až od {} ({} bodov). Dlhšie obdobia vyzerajú rovnako, lebo staršie snapshoty neexistujú. Zapni denné behy, aby sa história dopĺňala."),
    ("Demo account was reset on {} (demo line starts there; live history is separate).", "Demo účet bol vynulovaný {} (demo čiara začína tam; live história je oddelená)."),
    ("without {} paid in", "bez vkladu {}"),
    ("without {} withdrawn", "bez výberu {}"),
    ("Dashed line: your own money paid in", "Prerušovaná čiara: tvoje vložené peniaze"),
    ("paid in {}", "vložené {}"),
    ("result {}", "výsledok {}"),
    ("Your own money paid in", "Tvoje vložené peniaze"),
    ("Your own money", "Tvoje vložené peniaze"),
    ("live account since it was opened, from the broker's transactions", "živý účet od otvorenia, podľa pohybov u brokera"),
    ("Paid in", "Vklady spolu"),
    ("Withdrawn", "Výbery spolu"),
    ("Still in the account", "Vložené po odrátaní výberov"),
    ("Account value now", "Hodnota účtu podľa poslednej správy"),
    ("Profit or loss", "Zisk alebo strata"),
    ("lowest {}", "najmenej {}"),
    ("highest {}", "najviac {}"),
    ("{} to {}", "{} až {}"),
    ("Includes deposits and withdrawals", "Vrátane vkladov a výberov"),
    ("includes a deposit or an account reset", "vrátane vkladu alebo resetu účtu"),
    ("24 hours up to the latest report", "24 hodín do poslednej správy"),
    ("7 days up to the latest report", "7 dní do poslednej správy"),
    ("30 days up to the latest report", "30 dní do poslednej správy"),
    ("6 months up to the latest report", "6 mesiacov do poslednej správy"),
    ("12 months up to the latest report", "12 mesiacov do poslednej správy"),
    ("Year to date", "Od začiatku roka"),
    ("All snapshots", "Celá história"),
    ("1D", "1 d"),
    ("1W", "1 t"),
    ("1M", "1 m"),
    ("6M", "6 m"),
    ("1Y", "1 r"),
    ("YTD", "rok"),
    ("MAX", "všetko"),
    ("{} files in 14 days", "{} súborov za 14 dní"),
    // Reports and news
    ("Search reports", "Hľadať v správach"),
    ("All types", "Všetky druhy"),
    ("current", "aktuálne"),
    ("digest", "zhrnutie"),
    ("archive", "archív"),
    ("debug", "ladenie"),
    ("log", "záznam"),
    ("other", "iné"),
    ("Open folder", "Otvoriť priečinok"),
    ("No report matches the search.", "Hľadaniu nezodpovedá žiadna správa."),
    ("Choose a report on the left.", "Vyber správu zo zoznamu."),
    ("Only the beginning is shown. Open the folder for the whole file.", "Zobrazený je len začiatok. Celý súbor nájdeš v priečinku."),
    ("Copy", "Kopírovať"),
    ("Copied", "Skopírované"),
    ("Decision brief", "Rozhodnutia"),
    ("Portfolio overview", "Prehľad portfólia"),
    ("Detailed analysis", "Podrobná analýza"),
    ("Broker snapshot", "Stav u brokera"),
    ("Day trading brief", "Denné obchodovanie"),
    ("Watchlist research", "Prieskum sledovaných"),
    ("Analysis data", "Dáta analýzy"),
    ("Symbols without data", "Tituly bez dát"),
    ("No news yet. They arrive with the next analysis.", "Zatiaľ žiadne novinky. Prídu s ďalšou analýzou."),
    ("Search news", "Hľadať v novinkách"),
    ("Markets", "Trhy"),
    ("Slovakia", "Slovensko"),
    ("No news matches the search.", "Hľadaniu nezodpovedá žiadna novinka."),
    // Schedule
    ("Next: {}", "Najbližšie: {}"),
    ("Automatic runs may buy and sell on your live account.", "Automatika môže nakupovať a predávať na živom účte."),
    ("click a time to remove it", "kliknutím čas odstrániš"),
    ("Remove", "Odstrániť"),
    ("Add", "Pridať"),
    ("Enter a time such as 08:00.", "Zadaj čas v tvare 08:00."),
    ("Days", "Dni"),
    ("Mon", "Po"),
    ("Tue", "Ut"),
    ("Wed", "St"),
    ("Thu", "Št"),
    ("Fri", "Pi"),
    ("Sat", "So"),
    ("Sun", "Ne"),
    ("{} (in {})", "{} (o {})"),
    ("No times are set", "Nie je nastavený žiadny čas"),
    ("Catch up a missed run", "Dobehnúť zmeškané spustenie"),
    ("Runs once after sign-in when the computer was off at the set time", "Spustí sa raz po prihlásení, ak bol počítač v danom čase vypnutý"),
    ("Advanced", "Pokročilé"),
    ("Longest run (seconds)", "Najdlhší beh (sekundy)"),
    ("Time zone", "Časové pásmo"),
    ("Schedule saved", "Plán uložený"),
    // Tools
    ("Output", "Výstup"),
    ("Clear", "Vymazať"),
    ("Price history", "História cien"),
    ("downloads daily prices, never places orders", "stiahne denné ceny, nezadáva objednávky"),
    ("From", "Od"),
    ("Symbols", "Symboly"),
    ("AAPL MSFT (optional)", "AAPL MSFT (nepovinné)"),
    ("Include all tracked symbols", "Vrátane všetkých sledovaných titulov"),
    ("Download prices", "Stiahnuť ceny"),
    ("Enter the date as YYYY-MM-DD.", "Zadaj dátum v tvare RRRR-MM-DD."),
    ("Enter symbols or include all tracked ones.", "Zadaj symboly alebo zahrň všetky sledované."),
    ("Training data", "Tréningové dáta"),
    ("stays on this computer", "ostáva v tomto počítači"),
    ("Add to database", "Pridať do databázy"),
    ("No packs yet.", "Zatiaľ žiadne balíky."),
    ("Export today's data", "Exportovať dnešné dáta"),
    ("Own rules", "Vlastné pravidlá"),
    ("Check", "Skontrolovať"),
    ("Reload", "Načítať znova"),
    ("The rules are valid.", "Pravidlá sú v poriadku."),
    ("Rules saved.", "Pravidlá uložené."),
    // Settings
    ("Settings are locked so that your file is not overwritten. Repair it, then press Reload.", "Nastavenia sú zamknuté, aby sa tvoj súbor neprepísal. Oprav ho a stlač Načítať znova."),
    ("Allow automatic orders", "Povoliť automatické objednávky"),
    ("Off: the app only analyses and recommends", "Vypnuté: appka len analyzuje a odporúča"),
    ("Practice orders with virtual money", "Cvičné objednávky s virtuálnymi peniazmi"),
    ("Asks before it is turned on", "Pred zapnutím sa spýta"),
    ("0 means no limit", "0 znamená bez limitu"),
    ("Smallest order", "Najmenšia objednávka"),
    ("Largest part of a position to sell", "Najväčšia časť pozície na predaj"),
    ("Ignores the budget per trade and per day", "Ignoruje rozpočet na obchod a na deň"),
    ("Take part of the profit", "Vyberať časť zisku"),
    ("Sells part of a winning position to free cash", "Predá časť ziskovej pozície, aby uvoľnil hotovosť"),
    ("Drag, or click to type", "Potiahni alebo klikni a napíš"),
    ("Trade with real money?", "Obchodovať so skutočnými peniazmi?"),
    ("Without account limits, automatic runs can use all free cash. Losses are possible.", "Bez limitov môže automatika použiť všetku voľnú hotovosť. Môžeš prísť o peniaze."),
    ("Automatic runs will be able to buy and sell on your live account within the limits below. Losses are possible.", "Automatika bude môcť nakupovať a predávať na živom účte v rámci limitov. Môžeš prísť o peniaze."),
    ("Cancel", "Zrušiť"),
    ("Turn on", "Zapnúť"),
    ("Analysis", "Analýza"),
    ("Where the AI runs", "Kde beží AI"),
    ("Automatic", "Automaticky"),
    ("Only on this computer", "Len v tomto počítači"),
    ("Only online services", "Len online služby"),
    ("AI service", "Služba AI"),
    ("Other (OpenAI-compatible)", "Iná (kompatibilná s OpenAI)"),
    ("Decision model", "Model na rozhodovanie"),
    ("Writing model", "Model na písanie"),
    ("Finance model", "Finančný model"),
    ("Language of reports", "Jazyk správ"),
    ("English", "Angličtina"),
    ("Slovak", "Slovenčina"),
    ("Style", "Štýl"),
    ("How bold the recommendations are", "Aké odvážne sú odporúčania"),
    ("Balanced", "Vyvážený"),
    ("Careful", "Opatrný"),
    ("Bold", "Odvážny"),
    ("Very bold", "Veľmi odvážny"),
    ("Confidence needed to buy", "Istota potrebná na nákup"),
    ("Confidence needed to sell", "Istota potrebná na predaj"),
    ("Watchlist", "Sledované tituly"),
    ("click a symbol to remove it", "kliknutím titul odstrániš"),
    ("Nothing here yet.", "Zatiaľ nič."),
    ("Symbol, e.g. AAPL", "Symbol, napr. AAPL"),
    ("Keys", "Kľúče"),
    ("saved values are never shown", "uložené hodnoty sa nikdy nezobrazia"),
    ("new value to replace", "nová hodnota"),
    ("enter value", "zadaj hodnotu"),
    ("saved", "uložený"),
    ("not set", "chýba"),
    ("Save keys", "Uložiť kľúče"),
    ("Clear fields", "Vyprázdniť polia"),
    ("Empty fields leave the saved value as it is.", "Prázdne pole nechá uloženú hodnotu bez zmeny."),
    ("File", "Súbor"),
    ("All settings", "Všetky nastavenia"),
    ("Search settings", "Hľadať v nastaveniach"),
    ("empty", "prázdne"),
    ("This list is not valid JSON and was not applied.", "Zoznam nie je platný JSON, preto sa nepoužil."),
    ("Enter at least one key first.", "Najprv zadaj aspoň jeden kľúč."),
    ("Keys saved: {}", "Uložené kľúče: {}"),
    ("Keys were not saved: {}", "Kľúče sa neuložili: {}"),
    ("Settings saved", "Nastavenia uložené"),
    ("Settings were not saved: {}", "Nastavenia sa neuložili: {}"),
    // Icon next to the clock
    ("Open Portfolio Console", "Otvoriť Portfolio Console"),
    ("Hide window", "Skryť okno"),
    ("Turn automatic runs on", "Zapnúť automatiku"),
    ("Turn automatic runs off", "Vypnúť automatiku"),
    ("Open reports folder", "Otvoriť priečinok so správami"),
    ("Quit Portfolio Console", "Ukončiť Portfolio Console"),
    // Setup
    ("The program folder was not found", "Priečinok programu sa nenašiel"),
    ("Keep Portfolio Console inside the unpacked PortfolioAI folder and start it from there.", "Nechaj Portfolio Console v rozbalenom priečinku PortfolioAI a spúšťaj ju odtiaľ."),
    ("Finish the setup", "Dokonči nastavenie"),
    ("Download Python", "Stiahnuť Python"),
    ("Check again", "Skontrolovať znova"),
    ("Analysis components", "Súčasti analýzy"),
    ("Install", "Nainštalovať"),
    ("Settings file", "Súbor nastavení"),
    ("Create", "Vytvoriť"),
    ("Broker and AI keys", "Kľúče k brokerovi a AI"),
    ("Add keys", "Pridať kľúče"),
    ("Settings file created", "Súbor nastavení vytvorený"),
    // App
    ("Appearance", "Vzhľad"),
    ("Theme", "Téma"),
    ("System", "Podľa systému"),
    ("Light", "Svetlá"),
    ("Dark", "Tmavá"),
    ("Accent colour", "Farba zvýraznenia"),
    ("Emerald", "Smaragdová"),
    ("Blue", "Modrá"),
    ("Violet", "Fialová"),
    ("Amber", "Jantárová"),
    ("Rose", "Ružová"),
    ("Text size", "Veľkosť textu"),
    ("Language", "Jazyk"),
    ("Reduce motion", "Obmedziť pohyb"),
    ("Changes appear without animation", "Zmeny sa zobrazia bez animácie"),
    ("Updates", "Aktualizácie"),
    ("Installed version", "Nainštalovaná verzia"),
    ("Version {} is available", "K dispozícii je verzia {}"),
    ("Update now", "Aktualizovať"),
    ("Open download page", "Stránka na stiahnutie"),
    ("Your settings, keys, reports and history stay as they are.", "Nastavenia, kľúče, správy aj história ostanú bez zmeny."),
    ("You have the latest version.", "Máš najnovšiu verziu."),
    ("No release has been published yet.", "Zatiaľ nevyšlo žiadne vydanie."),
    ("Restart now", "Reštartovať"),
    ("Check for updates", "Skontrolovať aktualizácie"),
    ("Check once a day", "Kontrolovať raz denne"),
    ("Asks GitHub for the version number, nothing is sent", "Pýta sa GitHubu len na číslo verzie, nič neposiela"),
    ("Startup and window", "Spúšťanie a okno"),
    ("Start when I sign in", "Spustiť po prihlásení"),
    ("Opens Portfolio Console after you sign in to the computer", "Otvorí Portfolio Console po prihlásení do počítača"),
    ("Open as", "Otvoriť ako"),
    ("Window", "Okno"),
    ("Full window", "Na celú obrazovku"),
    ("Taskbar", "Na paneli úloh"),
    ("Hidden", "Skryté"),
    ("Icon next to the clock", "Ikona pri hodinách"),
    ("Quick access to reports and automatic runs", "Rýchly prístup k správam a automatike"),
    ("Keep running when the window is closed", "Po zatvorení okna bežať ďalej"),
    ("Quit from the icon next to the clock", "Ukončíš ju cez ikonu pri hodinách"),
    ("The icon next to the clock is not available on Linux.", "Ikona pri hodinách nie je na Linuxe k dispozícii."),
    ("The sign-in entry points to an older location.", "Položka po prihlásení ukazuje na staré miesto."),
    ("Repair", "Opraviť"),
    ("Find the app in system search", "Nájsť appku v hľadaní systému"),
    ("Search for “Portfolio Console” to open the app.", "Appku otvoríš vyhľadaním „Portfolio Console“."),
    ("Remove from search", "Odstrániť z hľadania"),
    ("The search entry points to an older location.", "Položka v hľadaní ukazuje na staré miesto."),
    ("The app is not in the system search yet.", "Appka zatiaľ nie je v hľadaní systému."),
    ("Add to search", "Pridať do hľadania"),
    ("Files", "Súbory"),
    ("Python command", "Príkaz Pythonu"),
    ("Works", "Funguje"),
    ("Components missing", "Chýbajú súčasti"),
    ("Not found", "Nenájdený"),
    ("Program folder", "Priečinok programu"),
    ("Open program folder", "Otvoriť priečinok programu"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_has_no_duplicates_and_keeps_placeholders() {
        let mut seen = std::collections::HashSet::new();
        for (en, sk) in SK {
            assert!(seen.insert(en), "duplicate: {en}");
            assert_eq!(
                en.matches("{}").count(),
                sk.matches("{}").count(),
                "placeholders differ: {en}"
            );
        }
    }
}
