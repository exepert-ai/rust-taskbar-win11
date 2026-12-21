//! topbar: the bar's settings window (the gear, "Bar settings" in the bar's right-click menu): sections on the left, the
//! rows of the chosen one on the right, drawn like rust-settings in the WinRust style. Every change applies at once.
//! Keys: Up/Down move, Left/Right pick in a row of choices, Enter/Space switch, Tab goes between the two sides, Esc closes.
use super::*;
use std::rc::Rc;

const CLASS: &str = "WinRustBarSettings"; // fg_covers() never takes it for a fullscreen app
const SIDE_W: i32 = 248; // the section list, logical px, before the first paint measures its names (SIDE_FIT)
const SIDE_MIN: i32 = 140; // narrowest list with names; dragging under RAIL_SNAP folds it to the rail
const SIDE_MAX: i32 = 420;
const RAIL_SNAP: i32 = 110;
const CONTENT_MIN: i32 = 480; // the rows never get narrower: the list folds to the rail first
const NAV_TOP: i32 = 12;
const NAV_H: i32 = 40;
const TOP: i32 = 76; // the first row under the section title
const ROW: i32 = 44;
const RAIL_W: i32 = 56; // the section list as icons only, on a narrow window
const CONTENT_MAX: i32 = 960; // the rows' column never gets wider; a wide or full-screen window centres it
// the edit control's messages (Win32::UI::Controls, a feature this crate does not otherwise need)
const EM_GETSEL: u32 = 0x00B0;
const EM_SETSEL: u32 = 0x00B1;
const EM_REPLACESEL: u32 = 0x00C2;
const EM_LIMITTEXT: u32 = 0x00C5;

/// The width the user gave the section list (dragging its edge, live while they drag), or the default; RAIL_W: icons.
fn want_side() -> i32 {
    if let Some(w) = SPLIT.get() {
        return w;
    }
    match crate::opt(Opt::SettingsSide) {
        0 => SIDE_FIT.get(),
        1 => RAIL_W,
        v => (v as i32).clamp(SIDE_MIN, SIDE_MAX),
    }
}

/// Width of the section list in a window `cw` logical px wide when the user wants it `want` wide: the icon rail when
/// they folded it, or when the rows would get narrower than CONTENT_MIN.
fn side_for(cw: i32, want: i32) -> i32 {
    if want <= RAIL_W || cw - want < CONTENT_MIN { RAIL_W } else { want }
}

fn side_w(cw: i32) -> i32 {
    side_for(cw, want_side())
}

/// Where a drag of the list's edge to logical `x` leaves it in a window `cw` wide: folded under RAIL_SNAP, otherwise
/// between SIDE_MIN and SIDE_MAX with CONTENT_MIN left for the rows.
fn split_to(x: i32, cw: i32) -> i32 {
    if x < RAIL_SNAP { RAIL_W } else { x.clamp(SIDE_MIN, SIDE_MAX.min(cw - CONTENT_MIN).max(SIDE_MIN)) }
}

/// The SettingsSide value that keeps the width `w`; 0 (no file) for the width that fits the names, `fit`.
fn side_value(w: i32, fit: i32) -> u32 {
    match w {
        w if w <= RAIL_W => 1,
        w if w == fit => 0,
        w => w as u32,
    }
}

/// The list's usual width: its longest section name (`name_w` logical px) whole, with the icon and the air around it.
fn side_fit(name_w: i32) -> i32 {
    (name_w + 46 + 56).clamp(SIDE_MIN, SIDE_MAX) // room for the search's count beside it too
}

/// (left, right) of the rows' column, logical px, in a window `cw` wide with a section list `sw` wide.
fn column(cw: i32, sw: i32) -> (i32, i32) {
    let (l, r) = (sw + 28, cw - 28);
    if r - l > CONTENT_MAX {
        let pad = (r - l - CONTENT_MAX) / 2;
        (l + pad, r - pad)
    } else {
        (l, r)
    }
}

/// A row of choices puts its chips on a second line when its label, the chips and the padding don't fit in `width`.
fn wraps(label_w: i32, chips_w: i32, width: i32) -> bool {
    label_w + chips_w + 48 > width
}

/// Each row's (top, height) under TOP, from the heights.
fn tops(heights: &[i32]) -> Vec<(i32, i32)> {
    let mut y = 0;
    heights
        .iter()
        .map(|&h| {
            let t = (y, h);
            y += h;
            t
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Side(usize),
    Row(usize),
    Chip(usize, usize),
    Full, // the full-screen button at the top right
    Split, // the edge between the section list and the rows: drag it to resize the list
    Search, // the search field (the box around the edit control)
    Clear,  // the × that empties it
}

enum Kind {
    Head,
    Radio(bool),
    Toggle(bool),
    Choice(Vec<String>, Option<usize>), // chips at the right end, the current one lit
    Action,
    Danger,
    Tip, // found by the search only: how to do something outside this window
}

struct Row {
    label: String,
    hint: String,
    kind: Kind,
    swatch: Option<u32>,
    confirm: bool, // a second click does it ("click again")
    act: Rc<dyn Fn(usize)>, // the chip's index for a Choice, 0 otherwise
    keys: String,               // more words the search finds the row by
    dots: Vec<u32>,             // colours shown after the label (a palette)
    marks: Vec<(usize, usize)>, // bytes of the label the search found, lit up
    src: Option<(usize, usize)>, // a search result's section and its place there
}

impl Row {
    fn new(label: impl Into<String>, kind: Kind, act: impl Fn(usize) + 'static) -> Row {
        Row { label: label.into(), hint: String::new(), kind, swatch: None, confirm: false, act: Rc::new(act), keys: String::new(), dots: Vec::new(), marks: Vec::new(), src: None }
    }
    fn hint(mut self, h: impl Into<String>) -> Row {
        self.hint = h.into();
        self
    }
    fn dots(mut self, d: Vec<u32>) -> Row {
        self.dots = d;
        self
    }
    fn keys(mut self, k: &str) -> Row {
        self.keys = k.to_string();
        self
    }
    fn swatch(mut self, c: u32) -> Row {
        self.swatch = Some(c);
        self
    }
    fn live(&self) -> bool {
        !matches!(self.kind, Kind::Head)
    }
}

fn head(label: &str) -> Row {
    Row::new(label, Kind::Head, |_| {})
}
fn radio(label: impl Into<String>, on: bool, f: impl Fn() + 'static) -> Row {
    Row::new(label, Kind::Radio(on), move |_| f())
}
fn toggle(label: &str, on: bool, f: impl Fn() + 'static) -> Row {
    Row::new(label, Kind::Toggle(on), move |_| f())
}
fn choice<T: Copy + PartialEq + 'static>(label: &str, opts: &[(T, String)], cur: T, f: impl Fn(T) + 'static) -> Row {
    let vals: Vec<T> = opts.iter().map(|o| o.0).collect();
    Row::new(label, Kind::Choice(opts.iter().map(|o| o.1.clone()).collect(), vals.iter().position(|&v| v == cur)), move |i| {
        if let Some(&v) = vals.get(i) {
            f(v)
        }
    })
}
fn flip(o: Opt) {
    crate::set_opt(o, (crate::opt(o) == 0) as u32);
}

thread_local! {
    static WIN: Cell<HWND> = const { Cell::new(null_mut()) };
    static SEC: Cell<usize> = const { Cell::new(0) };
    static FOCUS: Cell<Option<usize>> = const { Cell::new(None) }; // the keyboard's row in the content
    static IN_SIDE: Cell<bool> = const { Cell::new(true) }; // the keyboard is in the section list
    static KEYS: Cell<bool> = const { Cell::new(false) }; // the last input was a key: the focus ring shows
    static HOVER: Cell<Option<Hit>> = const { Cell::new(None) };
    static SCROLL: Cell<i32> = const { Cell::new(0) }; // logical px
    static ARMED: Cell<bool> = const { Cell::new(false) }; // a confirm row was clicked once
    static HITS: RefCell<Vec<(RECT, Hit)>> = const { RefCell::new(Vec::new()) }; // what the last paint drew where
    static TOPS: RefCell<Vec<(i32, i32)>> = const { RefCell::new(Vec::new()) }; // the rows' (top, height) at the last paint
    static FULL: Cell<Option<(WINDOWPLACEMENT, isize)>> = const { Cell::new(None) }; // full screen: where and how the window was
    static SPLIT: Cell<Option<i32>> = const { Cell::new(None) }; // the section list's width while its edge is dragged
    static SPLIT_DOWN: Cell<u32> = const { Cell::new(0) }; // when the edge was last pressed (a second press soon resets it)
    static SIDE_FIT: Cell<i32> = const { Cell::new(SIDE_W) }; // the list's usual width, from its names in the current font
    static QUERY: RefCell<String> = const { RefCell::new(String::new()) }; // what is typed into the search
    static EDIT: Cell<HWND> = const { Cell::new(null_mut()) }; // the search's edit control
    static EDIT_OLD: Cell<isize> = const { Cell::new(0) }; // its own window procedure, under ours
    static EDIT_FONT: Cell<HFONT> = const { Cell::new(null_mut()) };
    static EDIT_BRUSH: Cell<(HBRUSH, u32)> = const { Cell::new((null_mut(), 0)) }; // its background, and in which colour
    static EDIT_RC: Cell<(i32, i32, i32, i32)> = const { Cell::new((0, 0, 0, 0)) }; // where it was put last
    static COUNTS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) }; // results in each section, at the last search
    static REVEAL: Cell<bool> = const { Cell::new(false) }; // the next paint scrolls the focused row into view
    static HEAD_DY: Cell<i32> = const { Cell::new(0) }; // how far the title and rows sit lower (the search above them)
}

fn title() -> &'static str {
    t!("Настройки панели", "Bar settings", ja: "バーの設定", pt: "Configurações da barra", zh: "任务栏设置", es: "Configuración de la barra", de: "Leisteneinstellungen", fr: "Paramètres de la barre", tr: "Çubuk ayarları", tw: "工作列設定", ko: "작업 표시줄 설정")
}

/// (glyph, name, what it holds) of each section, in order.
fn sections() -> [(&'static str, &'static str, &'static str); 9] {
    [
        ("\u{E790}", t!("Тема и цвета", "Theme and colors", ja: "テーマと色", pt: "Tema e cores", zh: "主题与颜色", es: "Tema y colores", de: "Design und Farben", fr: "Thème et couleurs", tr: "Tema ve renkler", tw: "佈景主題與色彩", ko: "테마 및 색상"), t!("Готовый вид панели и окон и ваши цвета поверх него", "A ready-made look for the bar and windows, and your colors on top", ja: "バーとウィンドウのできあいの外観と、その上に適用する色", pt: "Uma aparência pronta para a barra e as janelas, e suas cores por cima", zh: "任务栏和窗口的现成外观，以及在其上的自定义颜色", es: "Un aspecto listo para la barra y las ventanas, y tus colores encima", de: "Ein fertiges Aussehen für Leiste und Fenster, darüber Ihre Farben", fr: "Une apparence prête à l’emploi pour la barre et les fenêtres, personnalisée avec vos couleurs", tr: "Çubuk ve pencereler için hazır görünüm; üstüne kendi renklerini ekle", tw: "工作列與視窗的現成外觀，以及套用在其上的自訂色彩", ko: "작업 표시줄과 창의 기본 모양 및 사용자 지정 색상")),
        ("\u{E8F1}", t!("Сохранённые виды", "Saved looks", ja: "保存した外観", pt: "Aparências salvas", zh: "已保存的外观", es: "Aspectos guardados", de: "Gespeicherte Designs", fr: "Apparences enregistrées", tr: "Kayıtlı görünümler", tw: "已儲存的外觀", ko: "저장된 모양"), t!("Свои наборы на любое настроение", "Your own looks for any mood", ja: "気分に合わせたオリジナルの外観", pt: "Suas próprias aparências para qualquer humor", zh: "随心保存自己的外观", es: "Tus propias apariencias para cada momento", de: "Eigene Designs für jede Stimmung", fr: "Vos apparences, selon vos envies", tr: "Her ruh hâline bir görünüm", tw: "依心情儲存自己的外觀", ko: "원하는 모양을 저장하고 다시 사용")),
        ("\u{E740}", t!("Положение и размер", "Position and size", ja: "位置とサイズ", pt: "Posição e tamanho", zh: "位置与大小", es: "Posición y tamaño", de: "Position und Größe", fr: "Position et taille", tr: "Konum ve boyut", tw: "位置與大小", ko: "위치 및 크기"), t!("У какого края экрана и насколько крупно", "Which edge of the screen, and how big", ja: "画面のどの端に置くか、どのくらいの大きさか", pt: "Em qual borda da tela e de que tamanho", zh: "位于屏幕哪一边，以及大小", es: "En qué borde de la pantalla y de qué tamaño", de: "An welchem Bildschirmrand und wie groß", fr: "Bord de l’écran et dimensions", tr: "Ekranın hangi kenarında, ne kadar büyük?", tw: "螢幕的哪一側，以及大小", ko: "작업 표시줄을 둘 화면 가장자리와 크기")),
        ("\u{E8A9}", t!("Кнопки на панели", "Buttons on the bar", ja: "バーのボタン", pt: "Botões na barra", zh: "任务栏按钮", es: "Botones de la barra", de: "Schaltflächen in der Leiste", fr: "Boutons de la barre", tr: "Çubuktaki düğmeler", tw: "工作列按鈕", ko: "작업 표시줄 버튼"), t!("Где они стоят и какие видны", "Where they sit and which are shown", ja: "ボタンの位置と表示するもの", pt: "Onde ficam e quais aparecem", zh: "按钮的位置以及显示哪些", es: "Dónde van y cuáles se muestran", de: "Wo sie stehen und welche angezeigt werden", fr: "Leur position et ceux qui sont affichés", tr: "Nerede duracaklar ve hangileri görünecek?", tw: "按鈕的位置與顯示項目", ko: "버튼 위치와 표시할 항목")),
        ("\u{E7F4}", t!("Окна и уведомления", "Windows and notifications", ja: "ウィンドウと通知", pt: "Janelas e notificações", zh: "窗口与通知", es: "Ventanas y notificaciones", de: "Fenster und Benachrichtigungen", fr: "Fenêtres et notifications", tr: "Pencereler ve bildirimler", tw: "視窗與通知", ko: "창 및 알림"), t!("Как ведут себя окна, мониторы и уведомления", "How windows, monitors and notifications behave", ja: "ウィンドウ、モニター、通知の動作", pt: "Como janelas, monitores e notificações se comportam", zh: "窗口、显示器和通知的行为", es: "Cómo se comportan las ventanas, los monitores y las notificaciones", de: "Wie sich Fenster, Monitore und Benachrichtigungen verhalten", fr: "Comportement des fenêtres, des écrans et des notifications", tr: "Pencereler, ekranlar ve bildirimler nasıl davransın?", tw: "視窗、顯示器與通知的運作方式", ko: "창, 모니터 및 알림 동작 설정")),
        ("\u{E7F8}", t!("Динамический остров", "Dynamic Island", ja: "ダイナミック アイランド", pt: "Ilha dinâmica", zh: "灵动岛"), t!("Капсула вверху экрана: часы, музыка, батарея", "A pill at the top of the screen: clock, music, battery", ja: "画面上部のピル: 時計、音楽、バッテリー", pt: "Uma cápsula no topo da tela: relógio, música, bateria", zh: "屏幕顶部的胶囊：时钟、音乐、电池")),
        ("\u{E774}", t!("Язык", "Language", ja: "言語", pt: "Idioma", zh: "语言", es: "Idioma", de: "Sprache", fr: "Langue", tr: "Dil", tw: "語言", ko: "언어"), t!("Язык всех программ WinRust", "The language of every WinRust program", ja: "すべての WinRust プログラムの言語", pt: "O idioma de todos os programas da WinRust", zh: "所有 WinRust 程序的语言", es: "El idioma de todos los programas de WinRust", de: "Die Sprache aller WinRust-Programme", fr: "Langue de tous les programmes WinRust", tr: "Tüm WinRust programlarının dili", tw: "所有 WinRust 程式的語言", ko: "모든 WinRust 프로그램의 언어")),
        ("\u{E77B}", t!("Профили", "Profiles"), t!("Все настройки WinRust в одном файле: сохранить, взять на другой ПК", "Every WinRust setting in one file: keep it, take it to another PC")),
        ("\u{E777}", t!("Сброс", "Reset", ja: "リセット", pt: "Restaurar", zh: "重置", es: "Restablecer", de: "Zurücksetzen", fr: "Réinitialiser", tr: "Sıfırla", tw: "重設", ko: "초기화"), t!("Тема, цвета, панель. Сохранённые виды останутся", "Theme, colors, bar. Saved looks stay", ja: "テーマ、色、バー。保存した外観は残ります", pt: "Tema, cores, barra. As aparências salvas permanecem", zh: "主题、颜色、任务栏。已保存的外观保留", es: "Tema, colores, barra. Los aspectos guardados se conservan", de: "Design, Farben, Leiste. Gespeicherte Designs bleiben erhalten", fr: "Thème, couleurs et barre. Les apparences enregistrées sont conservées", tr: "Tema, renkler ve çubuk sıfırlanır. Kayıtlı görünümler kalır", tw: "佈景主題、色彩、工作列。已儲存的外觀會保留", ko: "테마, 색상, 작업 표시줄을 초기화합니다. 저장한 모양은 유지됩니다.")),
    ]
}

pub(crate) fn style_name(s: i18n::style::Style) -> &'static str {
    use i18n::style::Style::*;
    match s {
        Normal => t!("Обычный", "Normal", ja: "通常", pt: "Normal", zh: "正常", tw: "標準", ko: "기본"),
        Terminal => t!("Терминал", "Terminal", ja: "ターミナル", pt: "Terminal", zh: "终端", tw: "終端機", ko: "터미널"),
        Dock => t!("Плавающий док", "Floating dock", ja: "フローティング ドック", pt: "Dock flutuante", zh: "悬浮停靠", es: "Dock flotante", de: "Schwebendes Dock", fr: "Dock flottant", tr: "Yüzen dock", tw: "懸浮停靠列", ko: "플로팅 도크"),
        Tiling => t!("Тайлинг", "Tiling", ja: "タイル表示", pt: "Lado a lado", zh: "平铺", es: "Mosaico", de: "Kacheln", fr: "Mosaïque", tr: "Döşeme", tw: "並排", ko: "창 타일링"),
        Road => t!("Белая дорога", "White road", ja: "白い道", pt: "Estrada branca", zh: "白色道路", es: "Camino blanco", de: "Weiße Straße", fr: "Route blanche", tr: "Beyaz yol", tw: "白色道路", ko: "화이트 로드"),
        Ruby => t!("Рубин", "Ruby", ja: "ルビー", pt: "Rubi", zh: "红宝石", es: "Rubí", de: "Rubin", fr: "Rubis", tr: "Yakut", tw: "紅寶石", ko: "루비"),
        Win98 => "Windows 98",
        Win7 => "Windows 7",
        Win11Light => t!("Windows 11 (светлая)", "Windows 11 Light", ja: "Windows 11 ライト", pt: "Windows 11 claro", zh: "Windows 11 浅色"),
        Win11Dark => t!("Windows 11 (тёмная)", "Windows 11 Dark", ja: "Windows 11 ダーク", pt: "Windows 11 escuro", zh: "Windows 11 深色"),
    }
}

pub(crate) fn side_name(s: i18n::style::Side) -> &'static str {
    use i18n::style::Side::*;
    match s {
        Bottom => t!("Снизу", "Bottom", ja: "下", pt: "Embaixo", zh: "底部", es: "Abajo", de: "Unten", fr: "Bas", tr: "Alt", tw: "底部", ko: "아래"),
        Top => t!("Сверху", "Top", ja: "上", pt: "Em cima", zh: "顶部", es: "Arriba", de: "Oben", fr: "Haut", tr: "Üst", tw: "頂端", ko: "위"),
        Left => t!("Слева", "Left", ja: "左", pt: "Esquerda", zh: "左侧", es: "Izquierda", de: "Links", fr: "Gauche", tr: "Sol", tw: "左側", ko: "왼쪽"),
        Right => t!("Справа", "Right", ja: "右", pt: "Direita", zh: "右侧", es: "Derecha", de: "Rechts", fr: "Droite", tr: "Sağ", tw: "右側", ko: "오른쪽"),
    }
}

pub(crate) fn size_name(n: u8) -> &'static str {
    match n {
        0 => t!("Маленькая", "Small", ja: "小", pt: "Pequena", zh: "小", es: "Pequeña", de: "Klein", fr: "Petit", tr: "Küçük", tw: "小", ko: "작게"),
        2 => t!("Большая", "Large", ja: "大", pt: "Grande", zh: "大", es: "Grande", de: "Groß", fr: "Grand", tr: "Büyük", tw: "大", ko: "크게"),
        _ => t!("Обычная", "Normal", ja: "通常", pt: "Normal", zh: "正常", tw: "標準", ko: "보통"),
    }
}

/// Repaints the bar in the new look; `moved` = its place or size may have changed too.
pub(crate) unsafe fn relook(moved: bool) {
    let bar = BAR.load(Relaxed) as HWND;
    if bar.is_null() {
        return; // `--preview settings`: no bar to move, and no work area of anyone else's to reserve
    }
    place(bar);
    if moved {
        bar_anim(bar);
    }
    apply_opacity(bar);
    InvalidateRect(bar, null(), 0);
}

/// Bar transparency. Below 100 % only the background fades: the bar is then drawn with per-pixel alpha (see `present`).
pub(crate) unsafe fn apply_opacity(hwnd: HWND) {
    layer(hwnd, i18n::style::bar_opacity() < 100);
}

fn pct(v: impl std::fmt::Display) -> String {
    format!("{v} %")
}

/// The colour picker for every group card's colour (Card colour).
unsafe fn pick_card_color() {
    let start = crate::color::opt_color(crate::opt(Opt::StartCardColor));
    crate::color_picker::open(WIN.get(), t!("Цвет карточек", "Card colour", ja: "カードの色", pt: "Cor dos cartões", zh: "卡片颜色", es: "Color de las tarjetas", de: "Kartenfarbe", fr: "Couleur des cartes"), start, card(), Rc::new(|c, last| {
        // live while it changes, written once at the end
        if last {
            crate::set_opt(Opt::StartCardColor, crate::color::color_opt(c));
        } else {
            crate::set_opt_live(Opt::StartCardColor, crate::color::color_opt(c));
        }
        let w = WIN.get();
        if !w.is_null() {
            InvalidateRect(w, null(), 0);
        }
        crate::fly::repaint_start();
    }));
}

/// The font picker for one of Start's text roles, live in Start and in this window.
unsafe fn pick_font(role: usize) {
    crate::font_picker::open(WIN.get(), role, winrust_common::style::ui_face(), Rc::new(move |f, last| {
        crate::fonts::set_pick(role, f, last);
        let w = WIN.get();
        if !w.is_null() {
            InvalidateRect(w, null(), 0);
        }
        crate::fly::repaint_start();
    }));
}

/// A row that opens the font picker for `role`.
fn font_row(label: &str, role: usize) -> Row {
    Row::new(label, Kind::Action, move |_| unsafe { pick_font(role) })
        .hint(crate::fonts::summary(role))
        .keys("font fonts typeface text size bold weight readability family")
}

/// Flips one of the parts a group's colour paints (the option stores what differs from heading + edge).
fn flip_part(bit: u32) {
    crate::set_opt(Opt::StartCardParts, crate::opt(Opt::StartCardParts) ^ bit);
}

fn part_on(bit: u32) -> bool {
    (crate::opt(Opt::StartCardParts) ^ 3) & bit != 0
}

/// Where chips `ws` wide (gap `gap`) go when they flow over lines `avail` wide: each one's x and line, and the lines.
fn chip_flow(ws: &[i32], avail: i32, gap: i32) -> (Vec<(i32, usize)>, usize) {
    let (mut x, mut line, mut out) = (0, 0, Vec::with_capacity(ws.len()));
    for &w in ws {
        if x > 0 && x + w > avail {
            x = 0;
            line += 1;
        }
        out.push((x, line));
        x += w + gap;
    }
    (out, if ws.is_empty() { 0 } else { line + 1 })
}

/// Start's size choices, with the size the user dragged Start to (px, 100 and up) lit as one more while it is in use.
fn with_custom(mut opts: Vec<(u32, String)>, cur: u32) -> Vec<(u32, String)> {
    if cur >= 100 {
        opts.push((cur, tf!("Свой · {} px", "Custom · {} px", cur)));
    }
    opts
}

/// The rows of section `s`, with what each one does.
unsafe fn rows(s: usize) -> Vec<Row> {
    use i18n::style::{self as st, ALL, PALS, Side, Theme};
    match s {
        0 => {
            let mut v = vec![head(t!("Тема", "Theme", ja: "テーマ", pt: "Tema", zh: "主题", es: "Tema", de: "Design", fr: "Thème", tr: "Tema", tw: "佈景主題", ko: "테마"))];
            for (k, &s) in ALL.iter().enumerate() {
                v.push(radio(style_name(s), s == style(), move || {
                    st::set_style(s);
                    relook(false);
                }).swatch(PALS[k].accent).hint(if s.beta() { "BETA" } else { "" }));
            }
            v.push(head(t!("Цвета поверх темы", "Colors on top of the theme", ja: "テーマの上に適用する色", pt: "Cores sobre o tema", zh: "在主题之上的颜色", es: "Colores sobre el tema", de: "Farben über dem Design", fr: "Couleurs personnalisées par-dessus le thème", tr: "Temanın üstüne renk ekle", tw: "覆蓋於佈景主題上的色彩", ko: "테마 색상 사용자 지정")));
            let names = [
                t!("Фон", "Background", ja: "背景", pt: "Fundo", zh: "背景", es: "Fondo", de: "Hintergrund", fr: "Arrière-plan", tr: "Arka plan", tw: "背景", ko: "배경"),
                t!("Линии и рамки", "Lines and borders", ja: "線と枠", pt: "Linhas e bordas", zh: "线条与边框", es: "Líneas y bordes", de: "Linien und Rahmen", fr: "Lignes et bordures", tr: "Çizgiler ve kenarlıklar", tw: "線條與邊框", ko: "선 및 테두리"),
                t!("Наведение", "Hover", ja: "ホバー", pt: "Passar o mouse", zh: "悬停", es: "Al pasar el puntero", fr: "Survol", tr: "Üzerine gelince", tw: "滑鼠懸停", ko: "마우스를 올렸을 때"),
                t!("Нажатие и выбранное", "Pressed and selected", ja: "押下中と選択中", pt: "Pressionado e selecionado", zh: "按下和选中", es: "Presionado y seleccionado", de: "Gedrückt und ausgewählt", fr: "Enfoncé et sélectionné", tr: "Basılı ve seçili", tw: "按下與選取", ko: "눌림 및 선택"),
                t!("Акцент", "Accent", ja: "アクセント", pt: "Destaque", zh: "强调色", es: "Énfasis", de: "Akzent", fr: "Accentuation", tr: "Vurgu", tw: "強調色", ko: "강조색"),
                t!("Текст", "Text", ja: "テキスト", pt: "Texto", zh: "文本", es: "Texto", fr: "Texte", tr: "Metin", tw: "文字", ko: "글자 크기"),
                t!("Второстепенный текст", "Secondary text", ja: "補助テキスト", pt: "Texto secundário", zh: "次要文本", es: "Texto secundario", de: "Sekundärer Text", fr: "Texte secondaire", tr: "İkincil metin", tw: "次要文字", ko: "보조 텍스트"),
            ];
            let cur = st::custom_colors().unwrap_or([u32::MAX; 7]);
            let p = st::pal();
            let now = [p.bg, p.line, p.hover, p.active, p.accent, p.text, p.dim]; // what is shown now: the dialog starts there
            for (i, n) in names.into_iter().enumerate() {
                let mine = if cur[i] != u32::MAX { t!("свой", "custom", ja: "カスタム", pt: "personalizada", zh: "自定义", es: "personalizado", de: "eigene", fr: "personnalisé", tr: "özel", tw: "自訂", ko: "사용자 지정") } else { "" };
                v.push(Row::new(n, Kind::Action, move |_| pick_color(i, now[i])).swatch(now[i]).hint(mine));
            }
            v.push(Row::new(t!("Вернуть цвета темы", "Back to the theme's colors", ja: "テーマの色に戻す", pt: "Voltar às cores do tema", zh: "恢复主题颜色", es: "Volver a los colores del tema", de: "Zurück zu den Farben des Designs", fr: "Rétablir les couleurs du thème", tr: "Temanın renklerine dön", tw: "還原為佈景主題色彩", ko: "테마 색상으로 되돌리기"), Kind::Danger, |_| {
                st::reset_custom();
                relook(false);
            }));
            v.push(head(t!("Прозрачность", "Transparency", ja: "透明度", pt: "Transparência", zh: "透明度", es: "Transparencia", de: "Transparenz", fr: "Transparence", tr: "Saydamlık", tw: "透明度", ko: "투명도")));
            let opts: Vec<_> = [100u8, 85, 70, 55, 40].into_iter().map(|v| (v, pct(v))).collect();
            v.push(choice(t!("Непрозрачность панели", "Bar opacity", ja: "バーの不透明度", pt: "Opacidade da barra", zh: "任务栏不透明度", es: "Opacidad de la barra", de: "Deckkraft der Leiste", fr: "Opacité de la barre", tr: "Çubuk opaklığı", tw: "工作列不透明度", ko: "작업 표시줄 불투명도"), &opts, st::bar_opacity(), |v| {
                st::set_bar_opacity(v);
                relook(false);
            }));
            v.push(toggle(t!("Прозрачный фон превью окон", "Transparent preview background", ja: "プレビューの背景を透過", pt: "Fundo transparente nas prévias", zh: "透明预览背景"), opt(Opt::PreviewGlass) != 0, || flip(Opt::PreviewGlass)));
            v
        }
        1 => {
            let list = st::themes();
            let now = Theme::current("");
            let mut v = vec![head(if list.is_empty() { t!("Пока пусто: настройте вид и сохраните", "None yet: set up a look and save it", ja: "まだありません: 外観を設定して保存してください", pt: "Nenhum ainda: monte uma aparência e salve", zh: "暂无：设置好外观后保存", es: "Ninguna todavía: crea una apariencia y guárdala", de: "Noch keine: Gestalten Sie ein Design und speichern Sie es", fr: "Aucune pour le moment : configurez une apparence et enregistrez-la", tr: "Henüz yok: bir görünüm ayarla ve kaydet", tw: "尚無外觀：設定好外觀後即可儲存", ko: "저장된 모양이 없습니다. 모양을 설정한 뒤 저장하세요.") } else { t!("Мои виды", "My looks", ja: "マイ外観", pt: "Minhas aparências", zh: "我的外观", es: "Mis aspectos", de: "Meine Designs", fr: "Mes apparences", tr: "Görünümlerim", tw: "我的外觀", ko: "내 모양") })];
            for (k, th) in list.iter().enumerate() {
                let accent = if th.colors[4] != u32::MAX { th.colors[4] } else { PALS[ALL.iter().position(|&s| s == th.style).unwrap_or(0)].accent };
                let same = (th.style, th.colors, th.opacity) == (now.style, now.colors, now.opacity);
                v.push(radio(th.name.clone(), same, move || {
                    if let Some(t) = st::themes().get(k) {
                        t.apply();
                        relook(false);
                    }
                }).swatch(accent).hint(style_name(th.style)));
            }
            // Follow Windows: one saved look for the light app mode, one for the dark; a click takes the next one
            if !list.is_empty() {
                let names = st::windows_looks();
                v.push(head(t!("Как в Windows", "Follow Windows", ja: "Windows に合わせる", pt: "Seguir o Windows", zh: "跟随 Windows")));
                for light in [true, false] {
                    let label = if light { t!("Светлый", "Light", ja: "ライト", pt: "Claro", zh: "浅色") } else { t!("Тёмный", "Dark", ja: "ダーク", pt: "Escuro", zh: "深色") };
                    let cur = if light { &names.light } else { &names.dark };
                    let hint = if cur.is_empty() { t!("Выбрать…", "Choose…", ja: "選択…", pt: "Escolher…", zh: "选择…").to_string() } else { cur.clone() };
                    v.push(Row::new(label, Kind::Action, move |_| {
                        let list = st::themes();
                        let mut names = st::windows_looks();
                        let slot = if light { &mut names.light } else { &mut names.dark };
                        let next = list.iter().position(|t| t.name == *slot).map_or(0, |i| (i + 1) % list.len().max(1));
                        if let Some(t) = list.get(next) {
                            *slot = t.name.clone();
                            let _ = st::set_windows_looks(&names);
                            relook(true);
                        }
                    }).hint(hint));
                }
                if names != st::WindowsLooks::default() {
                    v.push(Row::new(t!("Использовать постоянный вид", "Use the fixed look", ja: "固定の外観を使う", pt: "Usar aparência fixa", zh: "恢复固定外观"), Kind::Action, |_| {
                        let _ = st::set_windows_looks(&Default::default());
                        relook(true);
                    }));
                }
            }
            if !list.is_empty() {
                v.push(head("")); // the button on a card of its own
            }
            v.push(Row::new(t!("Запомнить то, что сейчас на экране", "Save what is on screen now", ja: "今の外観を保存", pt: "Salvar o que está na tela agora", zh: "保存当前外观", es: "Guardar lo que se ve ahora", de: "Aktuelle Ansicht speichern", fr: "Enregistrer l’apparence actuelle", tr: "Ekrandaki görünümü kaydet", tw: "儲存目前畫面外觀", ko: "현재 모양 저장"), Kind::Action, |_| {
                let mut list = st::themes();
                let name = |n: usize| tf!("Шаблон {}", "Template {}", ja: "テンプレート {}", pt: "Modelo {}", zh: "模板 {}", es: "Plantilla {}", de: "Vorlage {}", fr: "Modèle {}", tr: "Şablon {}", tw: "範本 {}", ko: "테마 {}", n);
                let n = (1..).find(|&n| !list.iter().any(|t| t.name == name(n))).unwrap_or(1);
                list.push(Theme::current(&name(n)));
                st::save_themes(&list);
            }));
            if !list.is_empty() {
                v.push(head(t!("Удалить шаблон", "Delete a template", ja: "テンプレートを削除", pt: "Excluir um modelo", zh: "删除模板", es: "Eliminar una plantilla", de: "Vorlage löschen", fr: "Supprimer un modèle", tr: "Şablonu sil", tw: "刪除範本", ko: "저장된 모양 삭제")));
                for (k, th) in list.iter().enumerate() {
                    v.push(Row::new(th.name.clone(), Kind::Danger, move |_| {
                        let mut list = st::themes();
                        if k < list.len() {
                            list.remove(k);
                            st::save_themes(&list);
                            relook(false);
                        }
                    }).hint(style_name(th.style)));
                }
            }
            v
        }
        2 => {
            let sides: Vec<_> = [Side::Bottom, Side::Top, Side::Left, Side::Right].into_iter().map(|s| (s, side_name(s).to_string())).collect();
            let delays: Vec<_> = [500u32, 1000, 2000, 5000].into_iter().map(|ms| (ms, tf!("{} с", "{} s", ja: "{} 秒", pt: "{} s", zh: "{} 秒", tr: "{} sn", tw: "{} 秒", ko: "{}초", ms as f32 / 1000.0))).collect();
            let sizes: Vec<_> = (0..3u8).map(|n| (n, size_name(n).to_string())).collect();
            let icons: Vec<_> = [50u8, 60, 70, 80, 90, 100].into_iter().map(|v| (v, pct(v))).collect();
            let mut app_icons = vec![(0u32, t!("Авто", "Auto", ja: "自動", pt: "Auto", zh: "自动").to_string())];
            app_icons.extend(crate::APP_ICON_SIZES.iter().map(|&v| (v, format!("{v} px"))));
            let texts: Vec<_> = [85u32, 100, 110, 125].into_iter().map(|v| (v, pct(v))).collect();
            let mut rows = vec![
                head(t!("Положение", "Position", ja: "位置", pt: "Posição", zh: "位置", es: "Posición", tr: "Konum", tw: "位置", ko: "위치")),
                choice(t!("Где панель", "Where the bar is", ja: "バーの位置", pt: "Onde fica a barra", zh: "任务栏位置", es: "Dónde está la barra", de: "Wo die Leiste ist", fr: "Position de la barre", tr: "Çubuk nerede dursun?", tw: "工作列所在位置", ko: "작업 표시줄 위치"), &sides, st::side(), |s| {
                    st::set_side(s);
                    relook(true);
                }),
                choice(t!("Прятать панель, пока она не нужна", "Hide the bar until needed", ja: "必要なときだけバーを表示", pt: "Esconder a barra até ser necessária", zh: "不用时隐藏任务栏", es: "Ocultar la barra hasta que haga falta", de: "Leiste ausblenden, bis sie gebraucht wird", fr: "Masquer la barre jusqu’à ce qu’elle soit nécessaire", tr: "Gerekene kadar çubuğu gizle", tw: "不使用時自動隱藏工作列", ko: "필요할 때까지 작업 표시줄 숨기기"), &[
                    (st::AutoHide::Off, t!("Нет", "Off", ja: "オフ", pt: "Não", zh: "关闭", es: "No", de: "Aus", fr: "Non", tr: "Kapalı", tw: "關閉", ko: "끔").to_string()),
                    (st::AutoHide::Smart, t!("Под окном", "Under windows", ja: "重なる時", pt: "Sob janelas", zh: "被遮挡时", es: "Bajo ventanas", de: "Bei Fenstern", fr: "Sous fenêtre", tr: "Pencerede", tw: "被遮擋時", ko: "창에 가릴 때").to_string()),
                    (st::AutoHide::Always, t!("Всегда", "Always", ja: "常に", pt: "Sempre", zh: "始终", es: "Siempre", de: "Immer", fr: "Toujours", tr: "Her zaman", tw: "一律", ko: "항상").to_string()),
                ], st::autohide_mode(), |m| {
                    st::set_autohide_mode(m); // the reserved strip comes or goes with it
                    relook(true);
                }),
                choice(t!("Прятать, если включено, через", "When hiding is on, hide after", ja: "自動的に隠すまでの時間", pt: "Com ocultação ativa, esconder após", zh: "启用隐藏时，延迟", es: "Con la ocultación activa, ocultar tras", de: "Wenn Ausblenden aktiv ist, ausblenden nach", fr: "Délai avant masquage automatique", tr: "Gizleme açıkken şu süre sonra gizle", tw: "啟用自動隱藏時，延遲隱藏", ko: "자동 숨김 대기 시간"), &delays, match crate::opt(Opt::HideDelay) { 0 => 2000, v => v }, |ms| {
                    crate::set_opt(Opt::HideDelay, if ms == 2000 { 0 } else { ms })
                }),
                head(t!("Размер", "Size", ja: "サイズ", pt: "Tamanho", zh: "大小", es: "Tamaño", de: "Größe", fr: "Taille", tr: "Boyut", tw: "大小", ko: "크기")),
                choice(t!("Панель", "Bar", ja: "バー", pt: "Barra", zh: "任务栏", es: "Barra", de: "Leiste", fr: "Barre", tr: "Çubuk", tw: "工作列", ko: "작업 표시줄"), &sizes, st::bar_size(), |n| {
                    st::set_bar_size(n);
                    relook(true);
                }),
                toggle(t!("Длина по содержимому", "Length fits the contents", ja: "内容に合わせた幅", pt: "Comprimento conforme o conteúdo", zh: "宽度适应内容", fr: "Longueur selon le contenu"), crate::opt(Opt::FitContent) != 0, || {
                    flip(Opt::FitContent);
                    relook(true);
                }),
                choice(t!("Значки", "Icons", ja: "アイコン", pt: "Ícones", zh: "图标", es: "Iconos", de: "Symbole", fr: "Icônes", tr: "Simgeler", tw: "圖示", ko: "아이콘"), &icons, st::icon_size(), |v| {
                    st::set_icon_size(v);
                    reload_icons();
                    relook(false);
                }),
                choice(t!("Значки программ", "App icons", ja: "アプリのアイコン", pt: "Ícones dos aplicativos", zh: "应用图标"), &app_icons, crate::opt(Opt::AppIconPx), |v| {
                    crate::set_opt(Opt::AppIconPx, v);
                    reload_icons(); // loaded again at exactly the new size: a stretched icon blurs
                    refresh_buttons();
                    second::invalidate();
                    relook(false);
                }),
                choice(t!("Метка запущенной программы", "Running app mark", ja: "実行中のアプリの印", pt: "Marca de app em execução", zh: "运行中应用的标记"), &[
                    (0, t!("Полоска", "Pill", ja: "ピル", pt: "Pílula", zh: "短条").to_string()),
                    (1, t!("Точка", "Dot", ja: "ドット", pt: "Ponto", zh: "圆点").to_string()),
                    (2, t!("Широкая", "Wide", ja: "ワイド", pt: "Larga", zh: "长条").to_string()),
                    (3, t!("Нет", "None", ja: "なし", pt: "Nenhuma", zh: "无").to_string()),
                ], crate::opt(Opt::IndicatorStyle), |v| {
                    crate::set_opt(Opt::IndicatorStyle, v);
                    second::invalidate();
                    relook(false);
                }),
                choice(t!("Текст", "Text", ja: "文字", pt: "Texto", zh: "文字", es: "Texto", fr: "Texte", tr: "Metin", tw: "文字", ko: "글자 크기"), &texts, match crate::opt(Opt::FontPct) { 0 => 100, p => p }, |v| {
                    crate::set_opt(Opt::FontPct, if v == 100 { 0 } else { v });
                    relook(false);
                }),
            ];
            if st::autohide() && st::style() != Style::Dock {
                rows.push(toggle(t!("Floating bar", "Floating bar", ja: "フローティングバー", pt: "Barra flutuante", zh: "悬浮任务栏", fr: "Barre flottante"), st::floating(), || {
                    st::set_floating(!st::floating());
                    relook(true);
                }));
            }
            rows
        }
        3 => {
            let tb = |f: fn()| move || {
                f();
                relook(true);
            };
            let cpu = [
                (0, t!("Выкл.", "Off", ja: "オフ", pt: "Desligado", zh: "关").to_string()),
                (1, "%".to_string()),
                (2, t!("График", "Graph", ja: "グラフ", pt: "Gráfico", zh: "波形").to_string()),
            ];
            let align = [(false, t!("По центру, как в Windows 11", "Centered, like Windows 11", ja: "中央 (Windows 11 風)", pt: "No centro, como no Windows 11", zh: "居中，如同 Windows 11", es: "Al centro (Windows 11)", de: "Zentriert wie in Windows 11", fr: "Centré, comme dans Windows 11", tr: "Windows 11 gibi ortada", tw: "置中，如同 Windows 11", ko: "가운데 정렬 (Windows 11 방식)").to_string()), (true, t!("Слева, как в Windows 10", "On the left, like Windows 10", ja: "左 (Windows 10 風)", pt: "À esquerda, como no Windows 10", zh: "靠左，如同 Windows 10", es: "A la izquierda (Windows 10)", de: "Links wie in Windows 10", fr: "À gauche, comme dans Windows 10", tr: "Windows 10 gibi solda", tw: "靠左，如同 Windows 10", ko: "왼쪽 정렬 (Windows 10 방식)").to_string())];
            let start = [(false, t!("Вместе с кнопками программ", "With the app buttons", ja: "アプリのボタンと一緒", pt: "Junto com os botões dos aplicativos", zh: "与应用按钮在一起", es: "Junto a los botones de las apps", de: "Zusammen mit den App-Schaltflächen", fr: "Avec les boutons des applications", tr: "Uygulama düğmeleriyle birlikte", tw: "與應用程式按鈕在一起", ko: "앱 버튼과 함께 배치").to_string()), (true, t!("Отдельно, в самом углу", "On its own, in the corner", ja: "単独で隅に配置", pt: "Sozinho, no canto", zh: "单独放在角落", es: "Aparte, en la esquina", de: "Für sich, in der Ecke", fr: "À part, dans le coin", tr: "Köşede tek başına", tw: "獨立放在角落", ko: "모서리에 따로 배치").to_string())];
            vec![
                head(t!("Где стоят", "Where they sit", ja: "配置", pt: "Onde ficam", zh: "位置", es: "Dónde van", de: "Wo sie stehen", fr: "Leur position", tr: "Nerede dursunlar?", tw: "位置", ko: "배치")),
                choice(t!("Кнопки программ", "App buttons", ja: "アプリのボタン", pt: "Botões dos aplicativos", zh: "应用按钮", es: "Botones de las apps", de: "App-Schaltflächen", fr: "Boutons des applications", tr: "Uygulama düğmeleri", tw: "應用程式按鈕", ko: "앱 버튼"), &align, st::align_left(), |on| {
                    st::set_align_left(on);
                    relook(true);
                }),
                choice(t!("Кнопка Пуск", "Start button", ja: "スタート ボタン", pt: "Botão Iniciar", zh: "开始按钮", es: "Botón Inicio", de: "Start-Schaltfläche", fr: "Bouton Démarrer", tr: "Başlat düğmesi", tw: "「開始」按鈕", ko: "시작 버튼"), &start, st::start_left(), |on| {
                    st::set_start_left(on);
                    relook(true);
                }),
                toggle(t!("Пуск перед поиском и задачами", "Start before Search and Task View", ja: "スタートを検索とタスク ビューの前に", pt: "Iniciar antes da Pesquisa e da Visão de Tarefas", zh: "开始按钮在搜索和任务视图之前", es: "Inicio antes de Buscar y Vista de tareas", de: "Start vor Suche und Aufgabenansicht", fr: "Démarrer avant Recherche et Affichage des tâches", tr: "Başlat, Arama ve Görev Görünümü'nden önce", tw: "「開始」按鈕位於「搜尋」和「工作檢視」之前", ko: "시작 버튼을 검색 및 작업 보기 앞에 배치"), crate::opt(Opt::StartFirst) != 0, tb(|| flip(Opt::StartFirst))),
                toggle(t!("Не группировать окна (показывать заголовки)", "Never combine taskbar buttons (show labels)", ja: "タスクバーのボタンを結合しない（ラベルを表示）", pt: "Nunca combinar botões (mostrar títulos)", zh: "从不合并任务栏按钮（显示标题）", es: "No combinar nunca los botones de la barra (mostrar etiquetas)", fr: "Ne pas combiner les boutons de la barre des tâches (afficher les libellés)", ko: "작업 표시줄 단추를 합치지 않음 (레이블 표시)"), crate::opt(Opt::NeverCombine) != 0, || {
                    flip(Opt::NeverCombine);
                    refresh_buttons();
                    second::invalidate();
                    relook(true);
                }),
                toggle(t!("Панели других экранов: те же кнопки, что на основной", "Bars on other screens: same buttons as the main bar", ja: "他の画面のバー: メインと同じボタン", pt: "Barras de outras telas: mesmos botões da principal", zh: "其他屏幕的任务栏：与主任务栏相同的按钮", es: "Barras de otras pantallas: los mismos botones que la principal", de: "Leisten anderer Bildschirme: dieselben Schaltflächen", fr: "Barres des autres écrans : mêmes boutons que la barre principale"), crate::opt(Opt::SideBarSame) != 0, || {
                    flip(Opt::SideBarSame);
                    second::invalidate();
                    relook(true);
                }),
                head(t!("Какие видны", "Which are shown", ja: "表示するボタン", pt: "Quais aparecem", zh: "显示哪些", es: "Cuáles se muestran", de: "Welche angezeigt werden", fr: "Éléments affichés", tr: "Hangileri görünsün?", tw: "顯示項目", ko: "표시할 항목")),
                toggle(t!("Поиск", "Search", ja: "検索", pt: "Pesquisa", zh: "搜索", es: "Buscar", de: "Suche", fr: "Recherche", tr: "Ara", tw: "搜尋", ko: "검색"), crate::opt(Opt::NoSearch) == 0, tb(|| flip(Opt::NoSearch))),
                toggle(t!("Широкое поле поиска", "Wide search field", ja: "幅の広い検索ボックス", pt: "Campo de pesquisa largo", zh: "宽搜索框", es: "Campo de búsqueda ancho", de: "Breites Suchfeld", fr: "Champ de recherche large", tr: "Geniş arama alanı", tw: "寬搜尋方塊", ko: "넓은 검색창"), crate::opt(Opt::SearchPill) != 0, tb(|| flip(Opt::SearchPill))),
                toggle(t!("Представление задач", "Task View", ja: "タスク ビュー", pt: "Visão de Tarefas", zh: "任务视图", es: "Vista de tareas", de: "Aufgabenansicht", fr: "Affichage des tâches", tr: "Görev Görünümü", tw: "工作檢視", ko: "작업 보기"), crate::opt(Opt::NoTaskView) == 0, tb(|| flip(Opt::NoTaskView))),
                toggle(t!("Кнопки перезагрузки и выключения", "Restart and shut down buttons", ja: "再起動とシャットダウンのボタン", pt: "Botões de reiniciar e desligar", zh: "重启和关机按钮", es: "Botones de reiniciar y apagar", de: "Schaltflächen für Neustart und Herunterfahren", fr: "Boutons Redémarrer et Arrêter", tr: "Yeniden başlat ve kapat düğmeleri", tw: "重新啟動與關機按鈕", ko: "다시 시작 및 종료 버튼"), crate::power_shown(), tb(|| crate::set_power_shown(!crate::power_shown()))),
                toggle(t!("Кнопка сна", "Sleep button", ja: "スリープ ボタン", pt: "Botão de suspender", zh: "睡眠按钮", es: "Botón de suspender", de: "Energiesparen-Schaltfläche", fr: "Bouton Veille"), crate::opt(Opt::NoPillSleep) == 0, tb(|| flip(Opt::NoPillSleep))),
                toggle(t!("Кнопка гибернации", "Hibernate button", ja: "休止状態ボタン", pt: "Botão de hibernar", zh: "休眠按钮", es: "Botón de hibernar", de: "Ruhezustand-Schaltfläche", fr: "Bouton Veille prolongée"), crate::opt(Opt::NoPillHibernate) == 0, tb(|| flip(Opt::NoPillHibernate)))
                    .hint(if crate::hibernate_available() { String::new() } else { t!("гибернация выключена в Windows", "hibernation is off in Windows", ja: "Windows で休止状態がオフです").to_string() }),
                toggle(t!("Пуск плиткой, как в Windows 11", "Start as a grid, like Windows 11", ja: "スタートをグリッド表示 (Windows 11 風)", pt: "Iniciar em grade, como no Windows 11", zh: "开始菜单网格布局，如同 Windows 11"), crate::opt(Opt::StartGrid) != 0, tb(|| flip(Opt::StartGrid))),
                toggle(t!("Число непрочитанных у Discord", "Discord's unread count", ja: "Discord の未読数", pt: "Contagem de não lidas do Discord", zh: "Discord 未读数"), crate::opt(Opt::NoDiscordCount) == 0, tb(|| flip(Opt::NoDiscordCount))),
                toggle(t!("Сенсорная клавиатура", "Touch keyboard", ja: "タッチ キーボード", pt: "Teclado virtual", zh: "触摸键盘", es: "Teclado táctil", de: "Touchtastatur", fr: "Clavier tactile", tr: "Dokunmatik klavye", tw: "觸控式鍵盤", ko: "터치 키보드"), crate::opt(Opt::Keyboard) != 0, tb(|| flip(Opt::Keyboard))),
                // Windows 10's "Always show all icons" is its default, Windows 11's per-icon choices seed the list instead
                toggle(t!("Все значки трея на панели", "Every tray icon on the bar", ja: "すべてのトレイ アイコンをバーに表示", pt: "Todos os ícones da bandeja na barra", zh: "所有托盘图标都显示在任务栏上"), st::tray_all(), tb(|| st::set_tray_all(!st::tray_all()))),
                // this window stays one right click on the bar away
                toggle(t!("Шестерёнка", "Settings gear", ja: "設定の歯車", pt: "Engrenagem", zh: "设置齿轮", es: "Engranaje de configuración", de: "Zahnrad für Einstellungen", fr: "Engrenage des paramètres", tr: "Ayar dişlisi", tw: "設定齒輪圖示", ko: "설정 톱니바퀴"), crate::opt(Opt::NoGear) == 0, tb(|| flip(Opt::NoGear))).hint(t!("эти настройки есть и по ПКМ на панели", "also on right-click on the bar", ja: "バーの右クリックでも開けます", pt: "também no botão direito da barra", zh: "右键任务栏也可打开", es: "también con clic derecho en la barra", de: "auch per Rechtsklick auf die Leiste", fr: "également par clic droit sur la barre", tr: "çubuğun sağ tık menüsünde de var", tw: "在工作列上按右鍵也可開啟", ko: "작업 표시줄을 우클릭해도 열 수 있습니다")),
                head(t!("Пуск", "Start", ja: "スタート", pt: "Iniciar", zh: "开始菜单", es: "Inicio", de: "Start", fr: "Démarrer")),
                toggle(t!("Баннер магазина модов в Пуске", "Mod store banner in Start", ja: "スタートの MOD ストア バナー", pt: "Faixa da loja de mods no Iniciar", zh: "开始菜单里的模组商店横幅", es: "Banner de la tienda de mods en Inicio", de: "Mod-Store-Banner im Start", fr: "Bannière de la boutique de mods dans Démarrer", tr: "Başlat'ta mod mağazası afişi", tw: "「開始」功能表中的模組商店橫幅", ko: "시작 메뉴의 모드 스토어 배너"), crate::opt(Opt::StartStore) != 0, tb(|| flip(Opt::StartStore))),
                choice(t!("Столбцы плиток", "Tile columns", ja: "タイルの列", pt: "Colunas de blocos", zh: "磁贴列数", es: "Columnas de mosaicos", de: "Kachelspalten", fr: "Colonnes de vignettes"),
                    &[(1u32, t!("Авто", "Auto", ja: "自動", pt: "Automático", zh: "自动", es: "Automático", de: "Automatisch", fr: "Auto").to_string()), (4, "4".to_string()), (5, "5".to_string()), (0, "6".to_string()), (7, "7".to_string()), (8, "8".to_string()), (9, "9".to_string()), (10, "10".to_string()), (12, "12".to_string())],
                    crate::opt(Opt::StartCols), |v| crate::set_opt(Opt::StartCols, v)),
                choice(t!("Ширина", "Width", ja: "幅", pt: "Largura", zh: "宽度", es: "Ancho", de: "Breite", fr: "Largeur"),
                    &with_custom(vec![(0u32, t!("Обычная", "Normal", ja: "標準").to_string()), (1, t!("Широкая", "Wide", ja: "広い").to_string()), (2, t!("Очень широкая", "Extra wide", ja: "とても広い").to_string()), (3, t!("Максимальная", "Widest", ja: "最大").to_string())], crate::opt(Opt::StartWidth)),
                    crate::opt(Opt::StartWidth), |v| crate::set_opt(Opt::StartWidth, v)),
                choice(t!("Высота", "Height", ja: "高さ", pt: "Altura", zh: "高度", es: "Alto", de: "Höhe", fr: "Hauteur"),
                    &with_custom(vec![(0u32, t!("Обычная", "Normal", ja: "標準").to_string()), (1, t!("Высокая", "Tall", ja: "高い").to_string()), (2, t!("Во весь экран", "Full height", ja: "画面いっぱい").to_string())], crate::opt(Opt::StartHeight)),
                    crate::opt(Opt::StartHeight), |v| crate::set_opt(Opt::StartHeight, v)),
                choice(t!("Группы закреплённых", "Pinned groups", ja: "ピン留めのグループ", pt: "Grupos fixados", zh: "固定分组", es: "Grupos anclados", de: "Angeheftete Gruppen", fr: "Groupes épinglés"),
                    &[(0u32, t!("Папки", "Folders", ja: "フォルダー").to_string()), (1, t!("Разделы с заголовком", "Sections with a heading", ja: "見出し付きのセクション").to_string())],
                    crate::opt(Opt::StartGroupStyle), |v| crate::set_opt(Opt::StartGroupStyle, v)),
                choice(t!("Плиток в ряду группы", "Tiles per group row", ja: "グループの 1 行のタイル数", pt: "Blocos por linha do grupo", zh: "每组每行磁贴数", es: "Mosaicos por fila de grupo", de: "Kacheln pro Gruppenzeile", fr: "Vignettes par ligne de groupe"),
                    &[(3u32, "3".to_string()), (0, "4".to_string()), (5, "5".to_string()), (6, "6".to_string())],
                    crate::opt(Opt::StartGroupTiles), |v| crate::set_opt(Opt::StartGroupTiles, v)),
                choice(t!("Отступы", "Spacing", ja: "間隔", pt: "Espaçamento", zh: "间距", es: "Espaciado", de: "Abstände", fr: "Espacement"),
                    &[(1u32, t!("Плотно", "Compact", ja: "狭い").to_string()), (0, t!("Удобно", "Comfortable", ja: "標準").to_string()), (2, t!("Свободно", "Spacious", ja: "広い").to_string())],
                    crate::opt(Opt::StartSpacing), |v| crate::set_opt(Opt::StartSpacing, v)),
                toggle(t!("Карточки групп", "Group cards", ja: "グループのカード", pt: "Cartões de grupo", zh: "分组卡片", es: "Tarjetas de grupo", de: "Gruppenkarten", fr: "Cartes de groupe"), crate::opt(Opt::StartGroupCards) != 0, || flip(Opt::StartGroupCards)),
                {
                    let one = crate::color::opt_color(crate::opt(Opt::StartCardColor));
                    Row::new(t!("Цвет карточек", "Card colour", ja: "カードの色", pt: "Cor dos cartões", zh: "卡片颜色", es: "Color de las tarjetas", de: "Kartenfarbe", fr: "Couleur des cartes"), Kind::Action, |_| pick_card_color())
                        .swatch(one.unwrap_or(card()))
                        .hint(one.map_or(t!("Тема", "Theme", ja: "テーマ").to_string(), crate::color::hex))
                        .keys("color colour picker rgb hex custom one all cards tint")
                },
                {
                    let names: Vec<(u32, String)> = std::iter::once((0u32, t!("Нет", "None", ja: "なし").to_string())).chain(crate::color::PALETTES.iter().enumerate().map(|(k, p)| (k as u32 + 1, p.name.to_string()))).collect();
                    let dots = crate::fly::card_palette().map_or(Vec::new(), |p| p.colors.to_vec());
                    choice(t!("Палитра групп", "Group palette", ja: "グループのパレット", pt: "Paleta dos grupos", zh: "分组调色板", es: "Paleta de grupos", de: "Gruppenpalette", fr: "Palette des groupes"), &names, crate::opt(Opt::StartCardPalette), |v| crate::set_opt(Opt::StartCardPalette, v))
                        .dots(dots)
                        .keys("colors colours theme template neon pastel ocean sunset forest synthwave nord dracula catppuccin gruvbox tokyo night mono")
                },
                choice(t!("Заголовок группы", "Heading position", ja: "見出しの位置", pt: "Posição do título", zh: "标题位置", es: "Posición del título", de: "Position der Überschrift", fr: "Position du titre"),
                    &[(0u32, t!("Внутри карточки", "Inside the card", ja: "カードの中").to_string()), (1, t!("Над карточкой", "Above the card", ja: "カードの上").to_string())],
                    crate::opt(Opt::StartHeadAbove), |v| crate::set_opt(Opt::StartHeadAbove, v))
                    .keys("heading header title group outside top start11 place"),
                choice(t!("Насыщенность цвета", "Card tint", ja: "色の濃さ", pt: "Intensidade da cor", zh: "颜色浓度", es: "Intensidad del color", de: "Farbstärke", fr: "Intensité de la couleur"),
                    &[(1u32, t!("Слабая", "Subtle", ja: "淡い").to_string()), (0, t!("Средняя", "Medium", ja: "標準").to_string()), (2, t!("Сильная", "Bold", ja: "濃い").to_string())],
                    crate::opt(Opt::StartCardTint), |v| crate::set_opt(Opt::StartCardTint, v)),
                toggle(t!("Заголовок цветом группы", "Colour the heading", ja: "見出しに色を付ける", pt: "Colorir o título", zh: "标题上色", es: "Colorear el título", de: "Überschrift einfärben", fr: "Colorer le titre"), part_on(1), || flip_part(1))
                    .hint(t!("читаемо всегда", "kept readable", ja: "常に読みやすく").to_string()),
                toggle(t!("Рамка цветом группы", "Colour the edge", ja: "枠に色を付ける", pt: "Colorir a borda", zh: "边框上色", es: "Colorear el borde", de: "Rand einfärben", fr: "Colorer le bord"), part_on(2), || flip_part(2)),
                toggle(t!("Полоса сбоку", "Side stripe", ja: "横のライン", pt: "Faixa lateral", zh: "侧边条", es: "Franja lateral", de: "Seitenstreifen", fr: "Bande latérale"), part_on(4), || flip_part(4)),
                choice(t!("RGB-подсветка", "RGB lighting", ja: "RGB ライティング", pt: "Iluminação RGB", zh: "RGB 灯效", es: "Iluminación RGB", de: "RGB-Beleuchtung", fr: "Éclairage RVB"),
                    &[(0u32, t!("Нет", "Off", ja: "オフ").to_string()), (1, t!("Волна", "Wave", ja: "ウェーブ").to_string()), (2, t!("Дыхание", "Breathing", ja: "呼吸").to_string()), (3, t!("Цикл", "Cycle", ja: "サイクル").to_string())],
                    crate::opt(Opt::StartRgb), |v| crate::set_opt(Opt::StartRgb, v))
                    .hint(t!("пока открыт Пуск", "while Start is open", ja: "スタートを開いている間").to_string())
                    .keys("rgb rainbow gaming lights glow animated border edge neon"),
                choice(t!("Скорость подсветки", "Lighting speed", ja: "ライティングの速さ", pt: "Velocidade da iluminação", zh: "灯效速度", es: "Velocidad de la iluminación", de: "Beleuchtungstempo", fr: "Vitesse de l’éclairage"),
                    &[(1u32, t!("Медленно", "Slow", ja: "遅い").to_string()), (0, t!("Обычно", "Normal", ja: "標準").to_string()), (2, t!("Быстро", "Fast", ja: "速い").to_string())],
                    crate::opt(Opt::StartRgbSpeed), |v| crate::set_opt(Opt::StartRgbSpeed, v))
                    .keys("rgb lighting speed"),
                {
                    let n = crate::fly::group_color_count();
                    let mut r = Row::new(t!("Сбросить цвета групп", "Clear group colours", ja: "グループの色をリセット", pt: "Limpar cores dos grupos", zh: "清除分组颜色", es: "Quitar colores de grupos", de: "Gruppenfarben zurücksetzen", fr: "Effacer les couleurs des groupes"), Kind::Action, |_| crate::fly::clear_group_colors())
                        .hint(tf!("своих цветов: {}", "{} with their own", n))
                        .keys("reset remove colours colors right-click group");
                    r.confirm = true;
                    r
                },
                toggle(t!("Заголовки цветом акцента", "Headings in the accent colour", ja: "見出しをアクセント色に", pt: "Títulos na cor de destaque", zh: "标题使用强调色", es: "Títulos en el color de énfasis", de: "Überschriften in der Akzentfarbe", fr: "Titres dans la couleur d’accentuation"), crate::opt(Opt::StartHeadAccent) != 0, || flip(Opt::StartHeadAccent)),
                toggle(t!("Названия на плитках", "Names on tiles", ja: "タイルに名前を表示", pt: "Nomes nos blocos", zh: "磁贴上显示名称", es: "Nombres en los mosaicos", de: "Namen auf Kacheln", fr: "Noms sur les vignettes"), crate::opt(Opt::StartNoLabels) == 0, || flip(Opt::StartNoLabels)),
                choice(t!("Значки на плитках", "Icons on tiles", ja: "タイルのアイコン", pt: "Ícones nos blocos", zh: "磁贴图标", es: "Iconos en los mosaicos", de: "Symbole auf Kacheln", fr: "Icônes des vignettes"),
                    &[(1u32, t!("Мелкие · 24", "Small · 24", ja: "小 · 24").to_string()), (0, t!("Обычные · 32", "Normal · 32", ja: "標準 · 32").to_string()), (2, t!("Крупные · 40", "Large · 40", ja: "大 · 40").to_string()), (3, t!("Очень крупные · 48", "Extra large · 48", ja: "特大 · 48").to_string()), (4, t!("Огромные · 64", "Huge · 64", ja: "最大 · 64").to_string())],
                    crate::opt(Opt::StartIconSize), |v| {
                        crate::set_opt(Opt::StartIconSize, v);
                        crate::fly::clear_icons(); // loaded again at the new size: sharp
                        crate::fly::repaint_start();
                    })
                    .keys("icon icons size bigger larger pinned apps tiles px"),
                toggle(t!("Анимация", "Animations", ja: "アニメーション", pt: "Animações", zh: "动画", es: "Animaciones", de: "Animationen", fr: "Animations"), crate::opt(Opt::StartNoAnim) == 0, || flip(Opt::StartNoAnim))
                    .hint(t!("и по настройке Windows", "also follows Windows", ja: "Windows の設定にも従う", pt: "segue também o Windows", zh: "也遵循 Windows 设置", es: "también sigue a Windows", de: "folgt auch Windows", fr: "suit aussi Windows").to_string()),
                choice(t!("Список всех приложений", "All apps list", ja: "すべてのアプリの一覧", pt: "Lista de todos os apps", zh: "所有应用列表", es: "Lista de todas las aplicaciones", de: "Liste aller Apps", fr: "Liste de toutes les applications"),
                    &[(0u32, t!("Под закреплёнными", "Below the pins", ja: "ピン留めの下").to_string()), (1, t!("На своей странице", "On its own page", ja: "別のページ").to_string()), (2, t!("Колонкой слева", "Column at the left", ja: "左の列").to_string())],
                    crate::opt(Opt::StartAllPage), |v| crate::set_opt(Opt::StartAllPage, v))
                    .hint(t!("колонка — для разделов", "the column: sections style", ja: "列はセクション表示のみ").to_string())
                    .keys("a-z az all apps list column start11 left page recently installed"),
                toggle(t!("Недавно установленные", "Recently installed", ja: "最近インストールしたもの", pt: "Instalados recentemente", zh: "最近安装", es: "Instalados recientemente", de: "Zuletzt installiert", fr: "Récemment installées"), crate::opt(Opt::StartNoRecent) == 0, || flip(Opt::StartNoRecent))
                    .hint(t!("за 14 дней, вверху списка", "last 14 days, at the top of the list", ja: "14 日以内、一覧の先頭").to_string())
                    .keys("new apps installed recent latest list"),
                toggle(t!("Файлы в поиске", "Files in search", ja: "検索にファイルを表示", pt: "Arquivos na pesquisa", zh: "搜索中显示文件", es: "Archivos en la búsqueda", de: "Dateien in der Suche", fr: "Fichiers dans la recherche"), crate::opt(Opt::StartNoFiles) == 0, || flip(Opt::StartNoFiles))
                    .hint(t!("из индекса rs-search: имена, размеры, даты", "from the rs-search index: names, sizes, dates", ja: "rs-search の索引から: 名前、サイズ、日付").to_string())
                    .keys("search files folders documents index find ext kind size date"),
                toggle(t!("Текст внутри файлов", "Text inside files", ja: "ファイル内の文字", pt: "Texto dentro dos arquivos", zh: "文件内的文字", es: "Texto dentro de archivos", de: "Text in Dateien", fr: "Texte dans les fichiers"), crate::opt(Opt::StartNoContent) == 0, || flip(Opt::StartNoContent))
                    .hint(t!("через поиск Windows", "through Windows Search", ja: "Windows Search を使用").to_string())
                    .keys("search content text inside documents pdf windows search"),
                head(t!("Шрифты", "Fonts", ja: "フォント", pt: "Fontes", zh: "字体", es: "Fuentes", de: "Schriften", fr: "Polices")),
                font_row(t!("Шрифт заголовков", "Headings font", ja: "見出しのフォント", pt: "Fonte dos títulos", zh: "标题字体", es: "Fuente de los títulos", de: "Schrift der Überschriften", fr: "Police des titres"), crate::fonts::HEADINGS),
                font_row(t!("Шрифт названий приложений", "App names font", ja: "アプリ名のフォント", pt: "Fonte dos nomes dos apps", zh: "应用名称字体", es: "Fuente de los nombres de apps", de: "Schrift der App-Namen", fr: "Police des noms d’applications"), crate::fonts::APPS),
                font_row(t!("Шрифт текста Пуска", "Start text font", ja: "スタートの文字のフォント", pt: "Fonte do texto do Iniciar", zh: "开始菜单文字字体", es: "Fuente del texto de Inicio", de: "Schrift des Start-Texts", fr: "Police du texte de Démarrer"), crate::fonts::TEXT),
                {
                    let mut r = Row::new(t!("Шрифты темы", "Reset fonts", ja: "フォントをリセット", pt: "Restaurar fontes", zh: "重置字体", es: "Restablecer fuentes", de: "Schriften zurücksetzen", fr: "Réinitialiser les polices"), Kind::Action, |_| {
                        crate::fonts::reset_all();
                        crate::fly::repaint_start();
                    })
                    .hint(t!("все три — шрифтом темы", "all three back to the theme's", ja: "3 つともテーマのフォントに").to_string())
                    .keys("font fonts reset default theme");
                    r.confirm = true;
                    r
                },
                head(t!("Параметры", "Settings", ja: "設定", pt: "Configurações", zh: "设置", es: "Configuración", de: "Einstellungen", fr: "Paramètres")),
                choice(t!("Win+I открывает", "Win+I opens", ja: "Win+I で開くもの", pt: "Win+I abre", zh: "Win+I 打开", es: "Win+I abre", de: "Win+I öffnet", fr: "Win+I ouvre"),
                    &[(false, t!("Параметры WinRust", "WinRust Settings").to_string()), (true, t!("Параметры Windows", "Windows Settings", ja: "Windows の設定", pt: "Configurações do Windows", zh: "Windows 设置", es: "Configuración de Windows", de: "Windows-Einstellungen", fr: "Paramètres Windows").to_string())],
                    winrust_common::settings::native(), winrust_common::settings::set_native),
                head(t!("Виджеты", "Widgets", ja: "ウィジェット", pt: "Widgets", zh: "小组件", tr: "Araçlar", tw: "小工具", ko: "위젯")),
                choice(t!("Загрузка процессора", "Processor load", ja: "CPU 使用率", pt: "Uso do processador", zh: "处理器占用", es: "Carga del procesador", de: "Prozessorauslastung", fr: "Charge du processeur", tr: "İşlemci yükü", tw: "處理器使用率", ko: "CPU 사용량"), &cpu, crate::opt(Opt::CpuWidget), |v| {
                    crate::set_opt(Opt::CpuWidget, v);
                    crate::widgets::poll();
                    relook(true);
                }),
                toggle(t!("Занятая память", "Memory in use", ja: "メモリ使用率", pt: "Memória em uso", zh: "内存占用", es: "Memoria en uso", de: "Belegter Arbeitsspeicher", fr: "Mémoire utilisée", tr: "Kullanılan bellek", tw: "記憶體使用率", ko: "메모리 사용량"), crate::opt(Opt::MemWidget) != 0, tb(|| {
                    flip(Opt::MemWidget);
                    crate::widgets::poll();
                })),
                toggle(t!("Скорость сети", "Network speed", ja: "ネットワーク速度", pt: "Velocidade da rede", zh: "网速", es: "Velocidad de red", de: "Netzwerkgeschwindigkeit", fr: "Débit réseau", tr: "Ağ hızı", tw: "網路速度", ko: "네트워크 속도"), crate::opt(Opt::NetWidget) != 0, tb(|| {
                    flip(Opt::NetWidget);
                    crate::widgets::poll();
                })),
            ]
        }
        4 => vec![
            head(t!("Окна", "Windows", ja: "ウィンドウ", pt: "Janelas", zh: "窗口", es: "Ventanas", de: "Fenster", fr: "Fenêtres", tr: "Pencereler", tw: "視窗", ko: "창")),
            toggle(t!("Прилипают к краям экрана и друг к другу", "Snap to screen edges and to each other", ja: "画面の端やほかのウィンドウに吸着", pt: "Grudam nas bordas da tela e umas nas outras", zh: "吸附到屏幕边缘和其他窗口", es: "Ajustar a los bordes de la pantalla y entre sí", de: "An Bildschirmränder und aneinander andocken", fr: "Ancrer aux bords de l’écran et entre elles", tr: "Ekran kenarlarına ve birbirine yasla", tw: "貼齊螢幕邊緣與其他視窗", ko: "창을 화면 가장자리 및 서로 맞춰 붙이기"), crate::stick(), || crate::set_stick(!crate::stick())),
            Row::new(t!("Разложить открытые окна плиткой", "Tile the open windows", ja: "開いているウィンドウを並べて表示", pt: "Organizar as janelas abertas lado a lado", zh: "平铺打开的窗口", es: "Organizar en mosaico las ventanas abiertas", de: "Offene Fenster kacheln", fr: "Disposer les fenêtres ouvertes en mosaïque", tr: "Açık pencereleri döşe", tw: "並排顯示開啟的視窗", ko: "열린 창을 나란히 배치"), Kind::Action, |_| {
                DestroyWindow(WIN.get()); // an action on the windows: this one gets out of the way, as the menu did
                tile_windows();
            })
            .hint("Ctrl+Alt+T"),
            head(t!("Несколько мониторов", "Several monitors", ja: "複数のモニター", pt: "Vários monitores", zh: "多显示器", es: "Varios monitores", de: "Mehrere Monitore", fr: "Plusieurs écrans", tr: "Birden çok ekran", tw: "多顯示器", ko: "다중 모니터")),
            toggle(t!("Панель на каждом мониторе", "A bar on every monitor", ja: "すべてのモニターにバー", pt: "Uma barra em cada monitor", zh: "每个显示器都有任务栏", es: "Una barra en cada monitor", de: "Eine Leiste auf jedem Monitor", fr: "Une barre sur chaque écran", tr: "Her ekranda bir çubuk", tw: "每個顯示器都顯示工作列", ko: "모든 모니터에 작업 표시줄 표시"), second::enabled(), || {
                second::set_enabled(!second::enabled());
                relook(true);
            }),
            toggle(t!("Панель каждого монитора: только его окна", "Each bar shows only its monitor's windows", ja: "各モニターのバーはそのモニターのウィンドウだけ", pt: "Cada barra mostra só as janelas do seu monitor", zh: "每个任务栏只显示本显示器的窗口", es: "Cada barra muestra solo las ventanas de su monitor", de: "Jede Leiste zeigt nur die Fenster ihres Monitors", fr: "Chaque barre affiche uniquement les fenêtres de son écran", tr: "Her çubuk yalnızca kendi ekranının pencerelerini gösterir", tw: "每個工作列僅顯示該顯示器的視窗", ko: "각 모니터의 작업 표시줄에 해당 모니터의 창만 표시"), crate::opt(Opt::OwnMonitor) != 0, || flip(Opt::OwnMonitor)),
            toggle(t!("Alt+Tab показывает окна только своего монитора", "Alt+Tab shows only the windows of its monitor", ja: "Alt+Tab はそのモニターのウィンドウだけを表示", pt: "Alt+Tab mostra só as janelas do próprio monitor", zh: "Alt+Tab 只显示本显示器上的窗口", es: "Alt+Tab muestra solo las ventanas de su monitor", de: "Alt+Tab zeigt nur die Fenster des eigenen Monitors", fr: "Alt+Tab affiche uniquement les fenêtres de l’écran concerné", tr: "Alt+Tab yalnızca bulunduğu ekranın pencerelerini gösterir", tw: "Alt+Tab 僅顯示目前顯示器的視窗", ko: "Alt+Tab에 현재 모니터의 창만 표시"), st::alttab_per_monitor(), || st::set_alttab_per_monitor(!st::alttab_per_monitor())),
            toggle(t!("Клик по кнопке с несколькими окнами показывает превью", "Clicking a button with several windows shows previews", ja: "複数ウィンドウのボタンをクリックするとプレビュー", pt: "Clicar num botão com várias janelas mostra miniaturas", zh: "点击多窗口按钮时显示预览", es: "Hacer clic en un botón con varias ventanas muestra vistas previas", de: "Ein Klick auf eine Schaltfläche mit mehreren Fenstern zeigt Vorschauen", fr: "Cliquer sur un bouton associé à plusieurs fenêtres affiche leurs aperçus", tr: "Birden çok penceresi olan düğmeye tıklayınca önizlemeleri göster", tw: "按一下包含多個視窗的按鈕時顯示預覽", ko: "여러 창이 있는 단추를 클릭하면 미리 보기 표시"), crate::opt(Opt::ClickPreview) != 0, || flip(Opt::ClickPreview)),
            toggle(t!("PrtSc снимает выбранную область", "PrtSc captures a region", ja: "PrtSc で範囲を切り取る", pt: "PrtSc captura uma região", zh: "PrtSc 截取所选区域", es: "ImprPant captura una región", de: "PrtSc erfasst einen Bereich", fr: "PrtSc capture une zone", tr: "PrtSc bir bölgeyi yakalar", tw: "按 PrtSc 擷取選取區域", ko: "PrtSc 키로 선택 영역 캡처"), crate::opt(Opt::PrtScRegion) != 0, || flip(Opt::PrtScRegion)),
            toggle(t!("Перехватывать Win+Shift+S / PrtSc", "Intercept Win+Shift+S / PrtSc", ja: "Win+Shift+S / PrtSc を横取り", zh: "接管 Win+Shift+S / PrtSc"), crate::opt(Opt::NoSnip) == 0, || flip(Opt::NoSnip)),
            toggle(t!("«Завершить процесс» в меню значка", "End process in the app menu", ja: "アプリのメニューに「プロセスを終了」", pt: "Finalizar processo no menu do app", zh: "应用菜单中显示“结束进程”", es: "Finalizar proceso en el menú de la app", fr: "Terminer le processus dans le menu de l’application", ko: "앱 메뉴에 '프로세스 종료' 표시"), crate::opt(Opt::NoKill) == 0, || flip(Opt::NoKill)),
            toggle(t!("Крупные карточки Alt+Tab", "Large Alt+Tab cards", ja: "Alt+Tab のカードを大きく", pt: "Cartões grandes no Alt+Tab", zh: "Alt+Tab 大卡片", es: "Tarjetas de Alt+Tab grandes", de: "Große Alt+Tab-Karten", fr: "Grandes vignettes Alt+Tab", tr: "Büyük Alt+Tab kartları", tw: "大型 Alt+Tab 卡片", ko: "Alt+Tab 미리 보기 크게 표시"), crate::opt(Opt::BigAltTab) != 0, || flip(Opt::BigAltTab)),
            toggle(t!("Alt+Tab: выбор окна мышью при наведении", "Alt+Tab: hovering picks a window", ja: "Alt+Tab: ポインターを重ねて選択", pt: "Alt+Tab: passar o mouse seleciona", zh: "Alt+Tab：鼠标悬停即选中", es: "Alt+Tab: pasar el ratón elige una ventana", de: "Alt+Tab: Zeigen wählt ein Fenster aus", fr: "Alt+Tab : survolez pour sélectionner une fenêtre", tr: "Alt+Tab: üzerine gelince pencereyi seç", tw: "Alt+Tab：滑鼠懸停即選取視窗", ko: "Alt+Tab에서 마우스를 올려 창 선택"), crate::opt(Opt::NoAltHover) == 0, || flip(Opt::NoAltHover)),
            head(t!("Уведомления", "Notifications", ja: "通知", pt: "Notificações", zh: "通知", es: "Notificaciones", de: "Benachrichtigungen", tr: "Bildirimler", tw: "通知", ko: "알림")),
            toggle(t!("Число новых на часах", "Count on the clock", ja: "時計に件数を表示", pt: "Contagem no relógio", zh: "在时钟上显示数量", es: "Contador en el reloj", de: "Anzahl an der Uhr", fr: "Nombre sur l'horloge", tr: "Saatte sayı", tw: "在時鐘上顯示數量"), crate::opt(Opt::NoNoteBadge) == 0, || flip(Opt::NoNoteBadge)),
            toggle(t!("Всплывают у часов (без Проводника)", "Pop up by the clock (without Explorer)", ja: "時計のそばに表示 (エクスプローラーなし)", pt: "Aparecem perto do relógio (sem o Explorer)", zh: "在时钟旁弹出（无资源管理器时）", es: "Aparecen junto al reloj (sin el Explorador)", de: "Erscheinen an der Uhr (ohne Explorer)", fr: "Afficher près de l’horloge (sans l’Explorateur)", tr: "Saatin yanında bildirim aç (Explorer olmadan)", tw: "在時鐘旁彈出（無檔案總管時）", ko: "Explorer 없이 시계 옆에 알림 표시"), crate::opt(Opt::NoToasts) == 0, || flip(Opt::NoToasts)),
        ]
        .into_iter()
        .chain(capture_rows())
        .collect(),
        5 => {
            let shapes = [(0u32, t!("Остров (парит)", "Island (floating)", ja: "アイランド (浮遊)", pt: "Ilha (flutuante)", zh: "岛（悬浮）").to_string()), (1, t!("Вырез (у края)", "Notch (on the edge)", ja: "ノッチ (端に接する)", pt: "Entalhe (na borda)", zh: "刘海（贴边）").to_string())];
            vec![
                head(t!("Остров", "Island", ja: "アイランド", pt: "Ilha", zh: "岛")),
                toggle(t!("Показывать вверху экрана", "Show at the top of the screen", ja: "画面上部に表示", pt: "Mostrar no topo da tela", zh: "在屏幕顶部显示"), crate::opt(Opt::Island) != 0, || {
                    flip(Opt::Island);
                    island::update();
                }),
                choice(t!("Форма", "Shape", ja: "形", pt: "Forma", zh: "形状"), &shapes, crate::opt(Opt::IslandNotch), |v| {
                    crate::set_opt(Opt::IslandNotch, v);
                    island::update();
                }),
                toggle(t!("Сворачивать в тонкую линию, когда ничего не происходит", "Fold into a thin line when nothing is going on", ja: "何もないときは細い線にたたむ", pt: "Recolher numa linha fina quando nada acontece", zh: "空闲时收起成细线"), crate::opt(Opt::IslandSlim) != 0, || {
                    flip(Opt::IslandSlim);
                    island::update();
                }),
                toggle(t!("Не сворачивать при воспроизведении", "Stay expanded during playback", ja: "再生中は展開したままにする", pt: "Manter expandida durante a reprodução", zh: "播放时保持展开"), crate::opt(Opt::IslandKeepOpen) != 0, || {
                    flip(Opt::IslandKeepOpen);
                    island::update();
                }),
                Row::new(t!("Наведение раскрывает, клик закрепляет, правый клик открывает меню", "Hover to expand, click to pin, right-click for options", ja: "ホバーで展開、クリックで固定、右クリックでメニュー", pt: "Passe para expandir, clique para fixar, botão direito para opções", zh: "悬停展开，单击固定，右键打开菜单"), Kind::Head, |_| {}),
            ]
        }
        6 => {
            use i18n::Lang::*;
            let mut v = vec![head(t!("Язык всех программ WinRust", "The language of every WinRust program", ja: "すべての WinRust プログラムの言語", pt: "O idioma de todos os programas da WinRust", zh: "所有 WinRust 程序的语言", es: "El idioma de todos los programas de WinRust", de: "Die Sprache aller WinRust-Programme", fr: "Langue de tous les programmes WinRust", tr: "Tüm WinRust programlarının dili", tw: "所有 WinRust 程式的語言", ko: "모든 WinRust 프로그램의 언어"))];
            v.extend([En, Ru, Ja, Pt, Zh, Cs, Es, De, Fr, Tr, ZhTw, Ko].into_iter().map(|l| {
                radio(l.name(), l == lang!(), move || {
                    i18n::set_lang(l);
                    InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
                })
            }));
            v
        }
        7 => profile_rows(),
        _ => vec![
            head(t!("По умолчанию", "Defaults", ja: "既定値", pt: "Padrões", zh: "默认值", es: "Valores predeterminados", de: "Standardwerte", fr: "Valeurs par défaut", tr: "Varsayılanlar", tw: "預設值", ko: "기본값")),
            Row {
                confirm: true,
                ..Row::new(t!("Сбросить всё по умолчанию", "Reset everything to defaults", ja: "すべて初期設定に戻す", pt: "Restaurar tudo ao padrão", zh: "将所有设置恢复默认", es: "Restablecer todo a los valores predeterminados", de: "Alles auf Standard zurücksetzen", fr: "Tout réinitialiser aux valeurs par défaut", tr: "Her şeyi varsayılana sıfırla", tw: "將所有設定重設為預設值", ko: "모든 설정을 기본값으로 초기화"), Kind::Danger, |_| {
                    i18n::style::reset_all();
                    crate::OPTS.iter().for_each(|o| crate::set_opt(o.0, crate::default_of(o.0)));
                    crate::set_power_shown(true);
                    crate::set_stick(false);
                    second::set_enabled(true);
                    reset_shown();
                    relook(true);
                })
            },
        ],
    }
}

/// Bar settings › Profiles: the saved ones (a click applies), saving these settings, and files for other PCs.
fn profile_rows() -> Vec<Row> {
    use winrust_common::profile::{Dirs, saved};
    let list = saved(&Dirs::current());
    let mut v = vec![head(t!("Ваши профили", "Your profiles"))];
    for (name, path) in list.iter().cloned() {
        v.push(Row { confirm: true, ..Row::new(name, Kind::Action, move |_| unsafe { crate::profiles::apply(WIN.get(), &path) }).hint(t!("Применить (панель перезапустится)", "Apply (the bar starts again)")) });
    }
    v.push(Row::new(t!("Сохранить эти настройки как…", "Save these settings as…"), Kind::Action, |_| unsafe { crate::profiles::save_as(WIN.get()) }).keys("profile template preset backup save"));
    if !list.is_empty() {
        v.push(head(t!("Удалить профиль", "Delete a profile")));
        for (name, path) in list {
            v.push(Row::new(name, Kind::Danger, move |_| crate::profiles::delete(&path)));
        }
    }
    v.push(head(t!("Другой ПК", "Another PC")));
    v.push(Row::new(t!("Экспорт в файл…", "Export to a file…"), Kind::Action, |_| unsafe { crate::profiles::export_file(WIN.get()) }).keys("profile share transfer copy usb"));
    v.push(Row::new(t!("Импорт из файла…", "Import from a file…"), Kind::Action, |_| unsafe { crate::profiles::import_file(WIN.get()) }).keys("profile share transfer load restore"));
    v.push(Row::new(t!("Профиль хранит панель, «Пуск» с группами, закреплённые программы, вид, язык, поиск, файловый менеджер, диспетчер задач и моды. Положите его рядом с установщиком, и новый ПК будет настроен так же.", "A profile keeps the bar, Start and its groups, pinned apps, looks, language, search, the file manager, Task Manager and mods. Put one next to the installer and a new PC is set up the same way."), Kind::Head, |_| {}));
    v
}

/// Other screenshot apps' keys: they reach those apps also while Start or this window has the keyboard (handoff.rs).
fn capture_rows() -> Vec<Row> {
    use crate::{capture_keys as ck, handoff};
    let mut v = vec![head(t!("Клавиши других программ для скриншотов", "Keys of other screenshot apps"))];
    let rs: Vec<String> = handoff::rustshot_keys().into_iter().map(ck::name).collect();
    let also = if rs.is_empty() { String::new() } else { tf!(", из Rustshot: {}", ", from Rustshot: {}", rs.join(", ")) };
    v.push(Row::new(tf!("Доходят до них и при открытом «Пуске» или этих настройках: PrtSc{also}", "Reach them also while Start or these settings are open: PrtSc{also}"), Kind::Head, |_| {}));
    for c in handoff::own_keys() {
        v.push(Row::new(ck::name(c), Kind::Danger, move |_| handoff::remove(c)).hint(t!("Убрать", "Remove")));
    }
    let recording = handoff::RECORDING.load(Relaxed);
    let refused = handoff::REFUSED.lock().unwrap().clone();
    let hint = if !refused.is_empty() {
        tf!("{refused} печатает текст: нужна F1–F24, PrtSc, Pause, Scroll Lock или клавиша с Ctrl, Alt, Win", "{refused} types text: use F1–F24, PrtSc, Pause, Scroll Lock, or a key with Ctrl, Alt or Win")
    } else {
        t!("Например F7", "For example F7").to_string()
    };
    let label = if recording { t!("Нажмите клавишу… (Esc — отмена)", "Press the key now… (Esc cancels)") } else { t!("Добавить клавишу…", "Add a key…") };
    v.push(Row::new(label, Kind::Action, |_| {
        handoff::REFUSED.lock().unwrap().clear();
        handoff::RECORDING.fetch_xor(true, Relaxed);
    }).hint(hint).keys("screenshot capture rustshot snip prtsc hotkey f7"));
    v
}

/// Draws the window again (a key was added from the keyboard hook).
pub(crate) unsafe fn repaint() {
    let w = WIN.get();
    if !w.is_null() {
        InvalidateRect(w, null(), 0);
    }
}

/// What is typed into the search, trimmed; empty when nothing is.
fn query() -> String {
    QUERY.with_borrow(|q| q.trim().to_string())
}

fn searching() -> bool {
    !query().is_empty()
}

fn placeholder() -> &'static str {
    t!("Найти параметр", "Find a setting", ja: "設定を検索", pt: "Localizar uma configuração", zh: "查找设置", es: "Buscar una configuración", de: "Einstellung suchen", fr: "Rechercher un paramètre", tr: "Bir ayar bul", tw: "尋找設定", ko: "설정 찾기")
}

/// The rows on the right: the chosen section's, or what the search found in every section.
unsafe fn shown_rows() -> Vec<Row> {
    let q = query();
    if q.is_empty() {
        return rows(SEC.get());
    }
    let (v, counts) = search_rows(&q);
    COUNTS.set(counts);
    v
}

/// The rows of every section (and the tips) that `q` finds, live as they are in their section, under a caption naming
/// where they are: the blocks (a section's rows under one caption) with the best match first, rows in their own order.
/// Also how many each section has.
unsafe fn search_rows(q: &str) -> (Vec<Row>, Vec<usize>) {
    use settings_search as ss;
    let words = ss::words(q);
    let secs = sections();
    let mut counts = vec![0; secs.len()];
    let mut groups: Vec<(i32, usize, Vec<Row>)> = Vec::new();
    let all = (0..secs.len()).map(|s| (s, rows(s))).chain(std::iter::once((secs.len(), tips())));
    for (s, rs) in all {
        let (sec_name, sec_sub) = secs.get(s).map_or((t!("Советы", "Tips", ja: "ヒント", pt: "Dicas", zh: "提示", es: "Consejos", de: "Tipps", fr: "Astuces"), ""), |x| (x.1, x.2));
        let section = format!("{sec_name} {sec_sub}");
        let mut caption = String::new();
        let (mut best, mut out) = (0, Vec::new());
        let block = |best: &mut i32, out: &mut Vec<Row>, groups: &mut Vec<(i32, usize, Vec<Row>)>| {
            if !out.is_empty() {
                groups.push((std::mem::take(best), s, std::mem::take(out)));
            }
        };
        for (k, mut r) in rs.into_iter().enumerate() {
            if let Kind::Head = r.kind {
                block(&mut best, &mut out, &mut groups);
                caption = r.label.clone();
                continue;
            }
            let chips = match &r.kind {
                Kind::Choice(o, _) => o.join(" "),
                _ => String::new(),
            };
            let doc = ss::Doc { label: &r.label, chips: &chips, hint: &r.hint, caption: &caption, section: &section, keys: &r.keys };
            let Some(found) = ss::score(&words, &doc) else { continue };
            best = best.max(found.score);
            if out.is_empty() {
                out.push(head(&if caption.is_empty() { sec_name.to_string() } else { format!("{sec_name} › {caption}") }));
            }
            r.marks = found.marks;
            r.src = Some((s, k));
            out.push(r);
            if let Some(c) = counts.get_mut(s) {
                *c += 1;
            }
        }
        block(&mut best, &mut out, &mut groups);
    }
    groups.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1))); // stable: equal blocks keep their order
    (groups.into_iter().flat_map(|g| g.2).collect(), counts)
}

/// What the bar does outside this window, which only the search shows.
fn tips() -> Vec<Row> {
    let tip = |label: &str, how: &str, keys: &str| Row::new(label, Kind::Tip, |_| {}).hint(how).keys(keys);
    vec![
        tip(t!("Размер Пуска", "Resize Start"), t!("Потяните край или угол Пуска, который не у панели; Ctrl+стрелки меняют его по шагу", "Drag an edge or corner of Start away from the bar; Ctrl+arrows step it"), "size width height bigger smaller edge corner drag columns"),
        tip(t!("Размер плитки", "Resize a tile"), t!("Правый щелчок по ней в Пуске → Размер: мелкая, средняя, широкая или крупная", "Right-click it in Start → Resize: Small, Medium, Wide or Large"), "tile size small medium wide large"),
        tip(t!("Свернуть группу", "Fold a group"), t!("Щелчок по её заголовку в Пуске; правый щелчок по заголовку сворачивает или разворачивает все", "Click its heading in Start; right-click a heading to fold or unfold them all"), "collapse expand group heading section"),
        tip(t!("Переименовать плитку", "Rename a tile"), t!("Правый щелчок по ней в Пуске → Переименовать", "Right-click it in Start → Rename"), "name label title"),
        tip(t!("Переставить в Пуске", "Rearrange Start"), t!("Перетащите плитки и целые группы, куда нужно", "Drag tiles and whole groups to where you want them"), "move order drop reorder group tile"),
        tip(t!("Добавить приложение в Пуск", "Add an app to Start"), t!("Перетащите его из папки или с рабочего стола на Пуск", "Drag it from a folder or the desktop onto Start"), "pin add app shortcut drop file"),
        tip(t!("Во весь экран", "Full screen"), t!("F11 или кнопка вверху справа; Esc возвращает", "F11 or the button at the top right; Esc goes back"), "maximize fullscreen window big"),
        tip(t!("Ширина списка разделов", "Resize this list"), t!("Потяните край между разделами и параметрами; двойной щелчок возвращает", "Drag the edge between the sections and the rows; a double-click puts it back"), "sidebar width sections narrow wide"),
    ]
}

/// The search field, logical (left, top, right, bottom): at the top of the section list, or above the page title while
/// the list is only icons.
fn field_rect(lw: i32, sw: i32) -> (i32, i32, i32, i32) {
    if sw <= RAIL_W {
        let (l, r) = column(lw, sw);
        (l, 14, r - 44, 50)
    } else {
        (10, 12, sw - 10, 48)
    }
}

/// Puts the keyboard in the search, its text selected (Ctrl+F, F3, a click on the field).
unsafe fn focus_search(h: HWND) {
    let e = EDIT.get();
    if !e.is_null() {
        SetFocus(e);
        SendMessageW(e, EM_SETSEL, 0, -1);
    }
    InvalidateRect(h, null(), 0);
}

/// Empties the search (the edit control tells us, and the section comes back).
unsafe fn clear_search() {
    let e = EDIT.get();
    if e.is_null() {
        QUERY.set(String::new());
    } else {
        SetWindowTextW(e, wide("").as_ptr());
    }
}

/// From the search to the first row it found (Down or Enter in the field).
unsafe fn leave_search(h: HWND) {
    SetFocus(h);
    let live: Vec<bool> = shown_rows().iter().map(Row::live).collect();
    IN_SIDE.set(false);
    KEYS.set(true);
    FOCUS.set(step(&live, None, true));
    REVEAL.set(true);
    InvalidateRect(h, null(), 0);
}

/// Deletes the word before the caret (Ctrl+Backspace), or the selection.
unsafe fn delete_word(e: HWND) {
    let (mut a, mut b) = (0u32, 0u32);
    SendMessageW(e, EM_GETSEL, &mut a as *mut u32 as WPARAM, &mut b as *mut u32 as LPARAM);
    if a == b {
        let n = GetWindowTextLengthW(e).max(0) as usize;
        let mut buf = vec![0u16; n + 1];
        GetWindowTextW(e, buf.as_mut_ptr(), n as i32 + 1);
        let t = &buf[..n];
        let mut i = (a as usize).min(n);
        while i > 0 && t[i - 1] == b' ' as u16 {
            i -= 1;
        }
        while i > 0 && t[i - 1] != b' ' as u16 {
            i -= 1;
        }
        SendMessageW(e, EM_SETSEL, i, b as LPARAM);
    }
    SendMessageW(e, EM_REPLACESEL, 1, wide("").as_ptr() as LPARAM);
}

/// The search's edit control, under our window procedure: the keys that leave it, Ctrl+A and Ctrl+Backspace, and the
/// placeholder while it is empty.
unsafe extern "system" fn edit_proc(e: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let old: WNDPROC = std::mem::transmute::<isize, WNDPROC>(EDIT_OLD.get());
    let parent = GetParent(e);
    match msg {
        WM_KEYDOWN => {
            let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
            match wp as u16 {
                VK_DOWN | VK_RETURN => {
                    leave_search(parent);
                    return 0;
                }
                VK_TAB => {
                    SetFocus(parent);
                    IN_SIDE.set(true);
                    KEYS.set(true);
                    InvalidateRect(parent, null(), 0);
                    return 0;
                }
                VK_ESCAPE => {
                    if GetWindowTextLengthW(e) > 0 {
                        SetWindowTextW(e, wide("").as_ptr());
                    } else {
                        SetFocus(parent);
                    }
                    return 0;
                }
                VK_F11 => {
                    SendMessageW(parent, WM_KEYDOWN, wp, lp);
                    return 0;
                }
                0x41 if ctrl => {
                    SendMessageW(e, EM_SETSEL, 0, -1);
                    return 0;
                }
                VK_BACK if ctrl => {
                    delete_word(e);
                    return 0;
                }
                _ => {}
            }
        }
        WM_CHAR if matches!(wp, 1 | 9 | 13 | 27 | 127) => return 0, // handled on the key: no beep, no box character
        WM_SETFOCUS | WM_KILLFOCUS => {
            InvalidateRect(parent, null(), 0); // the field's ring
        }
        WM_PAINT => {
            let r = CallWindowProcW(old, e, msg, wp, lp);
            if GetWindowTextLengthW(e) == 0 {
                let dc = GetDC(e);
                let of = SelectObject(dc, EDIT_FONT.get());
                SetBkMode(dc, TRANSPARENT as i32);
                let mut rc: RECT = zeroed();
                GetClientRect(e, &mut rc);
                rc.left += 2;
                text(dc, placeholder(), rc, pal().dim, DT_LEFT);
                SelectObject(dc, of);
                ReleaseDC(e, dc);
            }
            return r;
        }
        _ => {}
    }
    CallWindowProcW(old, e, msg, wp, lp)
}

/// One colour of the look, from the Windows colour dialog.
unsafe fn pick_color(i: usize, now: u32) {
    if let Some(c) = ask_color(WIN.get(), now) {
        i18n::style::set_custom_color(i, Some(c));
        relook(false);
    }
}

/// The Windows colour dialog, starting at `now`; None when cancelled.
pub(crate) unsafe fn ask_color(owner: HWND, now: u32) -> Option<u32> {
    use windows_sys::Win32::UI::Controls::Dialogs::{CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW};
    static CUST: std::sync::Mutex<[u32; 16]> = std::sync::Mutex::new([0xFFFFFF; 16]);
    let mut cust = CUST.lock().unwrap();
    let mut cc: CHOOSECOLORW = zeroed();
    cc.lStructSize = size_of::<CHOOSECOLORW>() as u32;
    cc.hwndOwner = owner;
    cc.rgbResult = now;
    cc.lpCustColors = cust.as_mut_ptr();
    cc.Flags = CC_RGBINIT | CC_FULLOPEN;
    (ChooseColorW(&mut cc) != 0).then_some(cc.rgbResult)
}

/// The next row the keyboard can stand on after `from`, downwards or upwards; stays put at the ends.
fn step(live: &[bool], from: Option<usize>, down: bool) -> Option<usize> {
    let mut i = from;
    loop {
        i = match (i, down) {
            (None, true) => Some(0),
            (None, false) => live.len().checked_sub(1),
            (Some(k), true) => (k + 1 < live.len()).then_some(k + 1),
            (Some(k), false) => k.checked_sub(1),
        };
        match i {
            None => return from.or_else(|| live.iter().position(|&l| l)),
            Some(k) if live[k] => return Some(k),
            _ => {}
        }
    }
}

/// How far rows laid out as `tops` can scroll in a content area `h` logical px high.
fn max_scroll(tops: &[(i32, i32)], h: i32) -> i32 {
    let total = tops.last().map_or(0, |&(t, rh)| t + rh);
    (TOP + total + 24 - h).max(0)
}

/// The scroll that shows a row at `(top, height)` whole, moving as little as possible from `now`.
fn keep_visible(now: i32, row: (i32, i32), h: i32) -> i32 {
    let (t, b) = (row.0, TOP + row.0 + row.1 + 12);
    now.min(t).max(b - h)
}

/// Full screen on the window's monitor, or back to where it was (F11, Esc, or the button at the top right).
unsafe fn toggle_full(h: HWND) {
    if let Some((wp, style)) = FULL.take() {
        SetWindowLongPtrW(h, GWL_STYLE, style);
        SetWindowPlacement(h, &wp);
        SetWindowPos(h, null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
        frame(h);
    } else {
        let mut wp: WINDOWPLACEMENT = zeroed();
        wp.length = size_of::<WINDOWPLACEMENT>() as u32;
        GetWindowPlacement(h, &mut wp);
        let style = GetWindowLongPtrW(h, GWL_STYLE);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
        let m = mi.rcMonitor;
        SetWindowLongPtrW(h, GWL_STYLE, (style & !(WS_OVERLAPPEDWINDOW as isize)) | WS_POPUP as isize | WS_VISIBLE as isize);
        SetWindowPos(h, HWND_TOP, m.left, m.top, m.right - m.left, m.bottom - m.top, SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
        FULL.set(Some((wp, style)));
    }
    InvalidateRect(h, null(), 0);
}

/// Bar settings at "Buttons on the bar", where Start's settings are (Start's right-click menu: Start settings...).
pub(crate) unsafe fn start_settings() {
    bar_settings();
    let h = WIN.get();
    if !h.is_null() {
        goto(h, 3);
    }
}

/// Opens the window, or brings the open one to the front.
pub(crate) unsafe fn island_settings() {
    bar_settings();
    let h = WIN.get();
    if !h.is_null() {
        goto(h, 5);
    }
}

pub(crate) unsafe fn bar_settings() {
    let w = WIN.get();
    if !w.is_null() && IsWindow(w) != 0 {
        if IsIconic(w) != 0 {
            ShowWindow(w, SW_RESTORE);
        }
        SetForegroundWindow(w);
        return;
    }
    fly::close(); // a flyout still open (the clock's, a menu) fades out
    let (hi, class) = (GetModuleHandleW(null()), wide(CLASS));
    let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hIcon: LoadIconW(hi, 1 as _), hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() };
    RegisterClassW(&wc); // 0 the second time: the class is there already
    // in the middle of the monitor the bar is on
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromWindow(BAR.load(Relaxed) as HWND, MONITOR_DEFAULTTOPRIMARY), &mut mi);
    let a = mi.rcWork;
    let (ww, wh) = (sc(840).min(a.right - a.left), sc(600).min(a.bottom - a.top));
    SEC.set(0); FOCUS.set(None); IN_SIDE.set(true); SCROLL.set(0); ARMED.set(false); HOVER.set(None); QUERY.set(String::new());
    let h = CreateWindowExW(0, class.as_ptr(), wide(title()).as_ptr(), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, a.left + (a.right - a.left - ww) / 2, a.top + (a.bottom - a.top - wh) / 2, ww, wh, null_mut(), null_mut(), hi, null());
    if h.is_null() {
        return;
    }
    WIN.set(h);
    // the search: a real edit control (screen readers, IME, clipboard, undo), placed by paint() inside its drawn box
    let font = CreateFontW(-sc(14), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(ui_face()).as_ptr());
    EDIT_FONT.set(font);
    let e = CreateWindowExW(0, wide("EDIT").as_ptr(), null(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32, 0, 0, 0, 0, h, null_mut(), hi, null());
    if !e.is_null() {
        SendMessageW(e, WM_SETFONT, font as WPARAM, 0);
        SendMessageW(e, EM_LIMITTEXT, 80, 0);
        EDIT_OLD.set(SetWindowLongPtrW(e, GWLP_WNDPROC, edit_proc as *const () as isize));
        EDIT_RC.set((0, 0, 0, 0));
        EDIT.set(e);
    }
    frame(h);
    ShowWindow(h, SW_SHOW);
    SetForegroundWindow(h);
}

/// Title bar and border in the style's colours (Windows 11; older Windows keeps its own), as in rust-settings.
/// The caption and border of another window of ours (the colour picker) in the style's colours.
pub(crate) unsafe fn frame_in_style(h: HWND) {
    frame(h);
}

unsafe fn frame(h: HWND) {
    let p = pal();
    let set = |attr: u32, v: u32| windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(h, attr, &v as *const u32 as _, 4);
    set(20, !style().light() as u32); // dark caption buttons, except on the light styles
    set(35, mix(p.bg, p.text, 0.03)); // caption: one surface with the section list
    set(36, p.text);
    set(34, mix(p.bg, p.text, 0.1));
    set(33, if style().square() { 1 } else { 2 });
}

/// The client width in px.
unsafe fn client_w(h: HWND) -> i32 {
    let mut rc: RECT = zeroed();
    GetClientRect(h, &mut rc);
    rc.right
}

/// The content height in logical px.
unsafe fn content_h(h: HWND) -> i32 {
    let mut rc: RECT = zeroed();
    GetClientRect(h, &mut rc);
    (rc.bottom as f32 / SCALE.get()) as i32
}

unsafe fn goto(h: HWND, s: usize) {
    if s != SEC.get() {
        SEC.set(s); FOCUS.set(None); SCROLL.set(0); ARMED.set(false);
    }
    InvalidateRect(h, null(), 0);
}

/// Runs row `i` (chip `opt` of a row of choices; a click beside the chips only puts the focus there) and shows the result.
unsafe fn activate(h: HWND, i: usize, opt: Option<usize>) {
    let Some(r) = shown_rows().into_iter().nth(i).filter(Row::live) else { return };
    let armed = ARMED.replace(false);
    if r.confirm && !armed {
        ARMED.set(true);
    } else if opt.is_some() || !matches!(r.kind, Kind::Choice(..)) {
        (r.act)(opt.unwrap_or(0));
    }
    if IsWindow(h) == 0 {
        return; // the action closed the window
    }
    SetWindowTextW(h, wide(title()).as_ptr()); // the language may have changed
    frame(h);
    InvalidateRect(h, null(), 0);
}

unsafe fn key(h: HWND, vk: u16) {
    let rs = shown_rows();
    let live: Vec<bool> = rs.iter().map(Row::live).collect();
    let n = sections().len();
    FOCUS.set(FOCUS.get().filter(|&i| i < live.len())); // a deleted template took its row away
    KEYS.set(true);
    match vk {
        VK_ESCAPE if FULL.get().is_some() => toggle_full(h), // Esc leaves full screen first
        VK_ESCAPE if searching() => clear_search(),    // then empties the search
        VK_F3 => {
            focus_search(h);
            return;
        }
        0x46 /* F */ if GetKeyState(VK_CONTROL as i32) < 0 => {
            focus_search(h);
            return;
        }
        VK_UP if !IN_SIDE.get() && searching() && FOCUS.get().is_some() && FOCUS.get() == step(&live, None, true) => {
            focus_search(h); // Up from the first result goes back to the search
            return;
        }
        VK_ESCAPE => {
            DestroyWindow(h);
            return;
        }
        VK_F11 => toggle_full(h),
        // Tab: the section list → the rows → the search → the list
        VK_TAB if !IN_SIDE.get() => {
            focus_search(h);
            return;
        }
        VK_TAB => IN_SIDE.set(false),
        VK_LEFT | VK_RIGHT if IN_SIDE.get() && GetKeyState(VK_CONTROL as i32) < 0 => {
            let lw = (client_w(h) as f32 / SCALE.get()) as i32;
            let now = side_w(lw);
            let to = if vk == VK_RIGHT { if now <= RAIL_W { SIDE_MIN } else { split_to(now + 20, lw) } } else { split_to(now - 20, lw).min(if now <= SIDE_MIN { RAIL_W } else { SIDE_MAX }) };
            crate::set_opt(Opt::SettingsSide, side_value(to, SIDE_FIT.get()));
        }
        VK_UP | VK_DOWN if IN_SIDE.get() => goto(h, if vk == VK_UP { SEC.get().saturating_sub(1) } else { (SEC.get() + 1).min(n - 1) }),
        VK_RIGHT | VK_RETURN if IN_SIDE.get() => IN_SIDE.set(false),
        VK_UP | VK_DOWN | VK_HOME | VK_END if !IN_SIDE.get() => {
            let to = match vk {
                VK_HOME => step(&live, None, true),
                VK_END => step(&live, None, false),
                _ => step(&live, FOCUS.get(), vk == VK_DOWN),
            };
            FOCUS.set(to);
        }
        VK_LEFT | VK_RIGHT if !IN_SIDE.get() => match FOCUS.get().and_then(|i| rs.get(i).map(|r| (i, &r.kind))) {
            Some((i, Kind::Choice(o, cur))) => {
                let c = cur.unwrap_or(0);
                let to = if vk == VK_LEFT { c.saturating_sub(1) } else { (c + 1).min(o.len() - 1) };
                if Some(to) != *cur {
                    activate(h, i, Some(to));
                }
            }
            _ if vk == VK_LEFT => IN_SIDE.set(true),
            _ => {}
        },
        VK_RETURN | VK_SPACE if !IN_SIDE.get() => {
            if let Some(i) = FOCUS.get() {
                activate(h, i, None);
            }
        }
        _ => return,
    }
    if !IN_SIDE.get() {
        FOCUS.set(FOCUS.get().or_else(|| step(&live, None, true)));
        if let Some(i) = FOCUS.get() {
            let row = TOPS.with_borrow(|t| t.get(i).copied()).unwrap_or((ROW * i as i32, ROW));
            SCROLL.set(keep_visible(SCROLL.get(), row, content_h(h) - HEAD_DY.get()));
        }
    }
    InvalidateRect(h, null(), 0);
}

unsafe fn hit(x: i32, y: i32) -> Option<Hit> {
    HITS.with_borrow(|v| pick(v, x, y))
}

/// What is under (x, y). A chip lies inside its row's rectangle, and the row alone does nothing on a row of choices,
/// so a chip wins whatever order the rectangles were recorded in (#414, #420, #432).
fn pick(v: &[(RECT, Hit)], x: i32, y: i32) -> Option<Hit> {
    let inside = |r: &RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
    let mut under = v.iter().rev().filter(|(r, _)| inside(r)).map(|&(_, h)| h);
    let first = under.next()?;
    Some(if matches!(first, Hit::Chip(..)) { first } else { under.find(|h| matches!(h, Hit::Chip(..))).unwrap_or(first) })
}

unsafe fn paint(h: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(h, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(h, &mut cr);
    let (cw, ch) = (cr.right, cr.bottom);
    let (dc, bmp) = (CreateCompatibleDC(wdc), CreateCompatibleBitmap(wdc, cw, ch));
    let old = SelectObject(dc, bmp);
    SetBkMode(dc, TRANSPARENT as i32);
    let p = pal();
    let (card, side, line) = (card(), mix(p.bg, p.text, 0.03), mix(p.bg, p.text, 0.1));
    let hover_c = mix(card, p.text, 0.06);
    let (face, gface) = (wide(ui_face()), wide(winrust_common::style::icon_face()));
    let font = |f: &[u16], px: i32, wt: i32| CreateFontW(-sc(px), 0, 0, 0, wt, 0, 0, 0, 1, 0, 0, 5, 0, f.as_ptr());
    let (f_body, f_title, f_small, f_head, f_glyph) = (font(&face, 14, 400), font(&face, 24, 600), font(&face, 12, 400), font(&face, 13, 600), font(&gface, 15, 400));
    let of = SelectObject(dc, f_body);
    let hov = HOVER.get();
    let keys = KEYS.get();
    let ring = |r: RECT, rad: i32| {
        fill(dc, r, p.accent, rad);
        fill(dc, RECT { left: r.left + sc(2), top: r.top + sc(2), right: r.right - sc(2), bottom: r.bottom - sc(2) }, card, rad - sc(4));
    };
    let mut hits = Vec::new();
    let lw = (cw as f32 / SCALE.get()) as i32; // the window's width in logical px
    let secs = sections();
    let longest = secs.iter().map(|s| text_size(dc, f_body, s.1).0).max().unwrap_or(0);
    SIDE_FIT.set(side_fit((longest as f32 / SCALE.get()).ceil() as i32));
    let sw = side_w(lw);
    let rail = sw <= RAIL_W;
    let mut tip: Option<(RECT, &str)> = None; // a name the list cannot show whole, beside the hovered section
    let q = query();
    let rs = shown_rows();
    let counts = COUNTS.with_borrow(|c| c.clone());
    let found = rs.iter().filter(|r| r.live()).count();
    let dy = if rail { 46 } else { 0 }; // the search above the title while the list is only icons
    HEAD_DY.set(dy);
    let nav_top = if rail { NAV_TOP } else { NAV_TOP + 46 };
    fill(dc, cr, p.bg, 0);
    winrust_common::style::backdrop(dc, RECT { left: sc(sw), ..cr }, SCALE.get());
    fill(dc, RECT { right: sc(sw), ..cr }, side, 0);
    fill(dc, RECT { left: sc(sw), right: sc(sw) + 1, ..cr }, line, 0);

    // the section list
    for (i, (glyph, name, _)) in secs.iter().enumerate() {
        let r = RECT { left: sc(if rail { 6 } else { 10 }), top: sc(nav_top + NAV_H * i as i32), right: sc(sw - if rail { 6 } else { 10 }), bottom: sc(nav_top + NAV_H * (i as i32 + 1) - 2) };
        let sel = q.is_empty() && i == SEC.get();
        // while searching: how many it found there (none: the section dims)
        let n_found = (!q.is_empty()).then(|| counts.get(i).copied().unwrap_or(0));
        let none = n_found == Some(0);
        if sel || hov == Some(Hit::Side(i)) {
            fill(dc, r, if sel { line } else { mix(side, p.text, 0.05) }, rr(16));
        }
        if sel {
            fill(dc, RECT { left: r.left, top: r.top + sc(10), right: r.left + sc(3), bottom: r.bottom - sc(10) }, p.accent, sc(3));
        }
        if sel && keys && IN_SIDE.get() {
            fill(dc, RECT { top: r.bottom - sc(2), ..r }, p.accent, 0);
        }
        SelectObject(dc, f_glyph);
        // a narrow window keeps only the icons; the section's name is still the title on the right
        let g = if rail { r } else { RECT { left: r.left + sc(12), right: r.left + sc(36), ..r } };
        text(dc, glyph, g, if sel { p.accent } else if none { mix(p.dim, side, 0.5) } else { p.dim }, DT_CENTER);
        let mut name_r = RECT { left: r.left + sc(46), ..r };
        if let Some(n) = n_found.filter(|&n| n > 0) {
            if rail {
                fill(dc, RECT { left: r.right - sc(14), top: r.top + sc(7), right: r.right - sc(7), bottom: r.top + sc(14) }, p.accent, sc(7));
            } else {
                let t = n.to_string();
                let bw = text_size(dc, f_small, &t).0 + sc(14);
                let cy = (r.top + r.bottom) / 2;
                let b = RECT { left: r.right - sc(8) - bw, top: cy - sc(10), right: r.right - sc(8), bottom: cy + sc(10) };
                fill(dc, b, mix(side, p.accent, 0.3), sc(10));
                SelectObject(dc, f_small);
                text(dc, &t, b, p.text, DT_CENTER);
                name_r.right = b.left - sc(6);
            }
        }
        SelectObject(dc, f_body);
        if !rail {
            text(dc, name, name_r, if sel { p.text } else if none { mix(p.dim, side, 0.4) } else { mix(p.dim, p.text, 0.5) }, DT_LEFT);
        }
        if hov == Some(Hit::Side(i)) && SPLIT.get().is_none() && (rail || text_size(dc, f_body, name).0 > r.right - r.left - sc(52)) {
            tip = Some((r, name));
        }
        hits.push((r, Hit::Side(i)));
    }
    // the list's edge: a line that lights up under the pointer and while dragged
    let split_on = SPLIT.get().is_some() || hov == Some(Hit::Split);
    if split_on {
        fill(dc, RECT { left: sc(sw) - 1, right: sc(sw) + 1, ..cr }, p.accent, 0);
    }
    hits.push((RECT { left: sc(sw) - sc(4), right: sc(sw) + sc(4), ..cr }, Hit::Split));

    // the chosen section
    let (cl, crt) = {
        let (l, r) = column(lw, sw);
        (sc(l), sc(r))
    };
    // the search field: a box drawn here with the edit control inside it
    let (fl, ft, fr_, fb_) = field_rect(lw, sw);
    let fr = RECT { left: sc(fl), top: sc(ft), right: sc(fr_), bottom: sc(fb_) };
    let edit = EDIT.get();
    let in_field = !edit.is_null() && GetFocus() == edit;
    fill(dc, fr, if in_field { p.accent } else if hov == Some(Hit::Search) { mix(line, p.text, 0.15) } else { line }, rr(12));
    let ring_w = if in_field { sc(2) } else { 1 };
    fill(dc, RECT { left: fr.left + ring_w, top: fr.top + ring_w, right: fr.right - ring_w, bottom: fr.bottom - ring_w }, card, rr(12) - ring_w);
    SelectObject(dc, f_glyph);
    text(dc, "\u{E721}", RECT { left: fr.left + sc(8), right: fr.left + sc(32), ..fr }, if in_field { p.accent } else { p.dim }, DT_CENTER);
    hits.push((fr, Hit::Search));
    let mut clear_w = 0;
    if !q.is_empty() {
        let cb = RECT { left: fr.right - sc(32), top: fr.top + sc(5), right: fr.right - sc(6), bottom: fr.bottom - sc(5) };
        if hov == Some(Hit::Clear) {
            fill(dc, cb, mix(card, p.text, 0.1), rr(8));
        }
        text(dc, "\u{E711}", cb, if hov == Some(Hit::Clear) { p.text } else { p.dim }, DT_CENTER);
        hits.push((cb, Hit::Clear));
        clear_w = sc(30);
    }
    if !edit.is_null() {
        let eh = sc(20);
        let et = (fr.top + fr.bottom - eh) / 2;
        let want = (fr.left + sc(36), et, (fr.right - sc(10) - clear_w - fr.left - sc(36)).max(sc(20)), eh);
        if EDIT_RC.replace(want) != want {
            SetWindowPos(edit, null_mut(), want.0, want.1, want.2, want.3, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
    let (name, sub): (&str, String) = if q.is_empty() {
        let (_, n, s) = secs[SEC.get().min(secs.len() - 1)];
        (n, s.to_string())
    } else {
        let sub = if found == 0 { String::new() } else if found == 1 { tf!("Найдена 1 настройка по запросу «{}»", "1 setting matches “{}”", q) } else { tf!("Найдено настроек: {} по запросу «{}»", "{} settings match “{}”", found, q) };
        (t!("Результаты поиска", "Search results", ja: "検索結果", pt: "Resultados da pesquisa", zh: "搜索结果", es: "Resultados de la búsqueda", de: "Suchergebnisse", fr: "Résultats de la recherche"), sub)
    };
    // full screen, at the top right of the column
    let full = FULL.get().is_some();
    let fb = RECT { left: crt - sc(36), top: sc(14), right: crt, bottom: sc(46) };
    if hov == Some(Hit::Full) {
        fill(dc, fb, mix(p.bg, p.text, 0.08), rr(10));
    }
    SelectObject(dc, f_glyph);
    text(dc, if full { "\u{E73F}" } else { "\u{E740}" }, fb, if hov == Some(Hit::Full) { p.text } else { p.dim }, DT_CENTER);
    hits.push((fb, Hit::Full));
    SelectObject(dc, f_title);
    text(dc, name, RECT { left: cl, top: sc(14 + dy), right: if rail { crt } else { fb.left - sc(8) }, bottom: sc(48 + dy) }, p.text, DT_LEFT);
    SelectObject(dc, f_small);
    text(dc, &sub, RECT { left: cl, top: sc(46 + dy), right: crt, bottom: sc(66 + dy) }, p.dim, DT_LEFT);
    if !q.is_empty() && found == 0 {
        SelectObject(dc, f_body);
        text(dc, &tf!("Нет настроек по запросу «{}»", "No settings match “{}”", q), RECT { left: cl, top: sc(TOP + dy + 24), right: crt, bottom: sc(TOP + dy + 50) }, p.text, DT_CENTER);
        SelectObject(dc, f_small);
        text(dc, t!("Попробуйте другое слово или выберите раздел слева", "Try another word, or pick a section on the left"), RECT { left: cl, top: sc(TOP + dy + 50), right: crt, bottom: sc(TOP + dy + 72) }, p.dim, DT_CENTER);
    }
    // a row of choices that does not fit on one line gets its chips on a second one
    let chips_w = |opts: &[String]| -> i32 {
        opts.iter().map(|o| (text_size(dc, f_small, o).0 + sc(22)).max(sc(48))).sum::<i32>() + sc(4) * (opts.len() as i32 - 1).max(0)
    };
    let logical = |v: i32| (v as f32 / SCALE.get()) as i32;
    let heights: Vec<i32> = rs
        .iter()
        .map(|r| match &r.kind {
            Kind::Choice(opts, _) => {
                let label = text_size(dc, f_body, &r.label).0 + if r.swatch.is_some() { sc(30) } else { 0 };
                if wraps(logical(label), logical(chips_w(opts)), logical(crt - cl)) {
                    let ws: Vec<i32> = opts.iter().map(|o| (text_size(dc, f_small, o).0 + sc(22)).max(sc(48))).collect();
                    let avail = crt - cl - sc(32) - if r.swatch.is_some() { sc(30) } else { 0 };
                    ROW + 8 + chip_flow(&ws, avail, sc(4)).1 as i32 * (ROW - 8)
                } else {
                    ROW
                }
            }
            Kind::Tip => ROW + 14, // its how-to on a second line
            _ => ROW,
        })
        .collect();
    let row_tops = tops(&heights);
    let view_h = logical(ch) - dy;
    let mut scroll = SCROLL.get();
    if REVEAL.take() {
        if let Some(&r) = FOCUS.get().and_then(|i| row_tops.get(i)) {
            scroll = keep_visible(scroll, r, view_h);
        }
    }
    let scroll = scroll.min(max_scroll(&row_tops, view_h));
    SCROLL.set(scroll);
    let saved = SaveDC(dc);
    IntersectClipRect(dc, sc(sw) + 1, sc(TOP + dy - 8), cw, ch);
    let end = row_tops.last().map_or(0, |&(t, rh)| t + rh);
    let y_of = |i: usize| sc(TOP + dy + row_tops.get(i).map_or(end, |r| r.0) - scroll);
    // one card behind each run of rows between captions
    let mut i = 0;
    while i < rs.len() {
        if !rs[i].live() {
            i += 1;
            continue;
        }
        let s = i;
        while i < rs.len() && rs[i].live() {
            i += 1;
        }
        fill(dc, RECT { left: cl, top: y_of(s), right: crt, bottom: y_of(i) }, card, rr(16));
    }
    for (i, r) in rs.iter().enumerate() {
        let rc = RECT { left: cl, top: y_of(i), right: crt, bottom: y_of(i + 1) };
        if rc.bottom < 0 || rc.top > ch {
            continue;
        }
        if let Kind::Head = r.kind {
            SelectObject(dc, f_head);
            text(dc, &r.label, RECT { left: cl + sc(4), top: rc.bottom - sc(30), right: crt, bottom: rc.bottom - sc(6) }, p.dim, DT_LEFT);
            continue;
        }
        // Reverse hit testing gives the choice chips priority over their enclosing row.
        hits.push((rc, Hit::Row(i)));
        if i > 0 && rs[i - 1].live() {
            fill(dc, RECT { left: cl + sc(16), top: rc.top, right: crt - sc(16), bottom: rc.top + 1 }, line, 0);
        }
        let focused = keys && !IN_SIDE.get() && FOCUS.get() == Some(i);
        let inner = RECT { left: rc.left + sc(4), top: rc.top + sc(3), right: rc.right - sc(4), bottom: rc.bottom - sc(3) };
        if focused {
            ring(inner, rr(12));
        }
        if hov == Some(Hit::Row(i)) && !matches!(r.kind, Kind::Choice(..)) {
            fill(dc, if focused { RECT { left: inner.left + sc(2), top: inner.top + sc(2), right: inner.right - sc(2), bottom: inner.bottom - sc(2) } } else { inner }, hover_c, rr(10));
        }
        let (mut lx, mut rx) = (rc.left + sc(16), rc.right - sc(16));
        let tall = heights[i] > ROW;
        let is_tip = matches!(r.kind, Kind::Tip);
        let lr = if is_tip { RECT { top: rc.top + sc(4), bottom: rc.top + sc(32), ..rc } } else if tall { RECT { bottom: rc.top + sc(ROW), ..rc } } else { rc }; // the label's line
        let cy = (lr.top + lr.bottom) / 2;
        hits.push((rc, Hit::Row(i))); // first: hit() takes the last match, so the chips below win over their row
        if let Some(c) = r.swatch {
            let d = sc(9);
            fill(dc, RECT { left: lx, top: cy - d, right: lx + 2 * d, bottom: cy + d }, line, 2 * d); // ring: the dot shows on any background
            fill(dc, RECT { left: lx + 1, top: cy - d + 1, right: lx + 2 * d - 1, bottom: cy + d - 1 }, c, 2 * d);
            lx += sc(30);
        }
        let mut label_c = p.text;
        match &r.kind {
            Kind::Radio(on) => {
                let d = sc(9);
                fill(dc, RECT { left: rx - 2 * d, top: cy - d, right: rx, bottom: cy + d }, if *on { p.accent } else { mix(card, p.text, 0.35) }, 2 * d);
                fill(dc, RECT { left: rx - 2 * d + sc(2), top: cy - d + sc(2), right: rx - sc(2), bottom: cy + d - sc(2) }, card, 2 * d);
                if *on {
                    fill(dc, RECT { left: rx - d - sc(4), top: cy - sc(4), right: rx - d + sc(4), bottom: cy + sc(4) }, p.accent, sc(8));
                    label_c = p.accent;
                }
                rx -= sc(30);
            }
            Kind::Toggle(on) => {
                let (w, th) = (sc(40), sc(22));
                let tr = RECT { left: rx - w, top: cy - th / 2, right: rx, bottom: cy - th / 2 + th };
                fill(dc, tr, if *on { p.accent } else { mix(card, p.text, 0.2) }, th);
                let k = th - sc(6);
                let kx = if *on { tr.right - k - sc(3) } else { tr.left + sc(3) };
                fill(dc, RECT { left: kx, top: tr.top + sc(3), right: kx + k, bottom: tr.top + sc(3) + k }, if *on { on_accent() } else { p.text }, k);
                rx -= w + sc(14);
            }
            Kind::Choice(opts, cur) => {
                SelectObject(dc, f_small);
                let ws: Vec<i32> = opts.iter().map(|o| (text_size(dc, f_small, o).0 + sc(22)).max(sc(48))).collect();
                // on one line the chips sit at the right end; a tall row has them under the label, flowing from the left
                let mut x = if tall { lx } else { rx - ws.iter().sum::<i32>() - sc(4) * (ws.len() as i32 - 1).max(0) };
                let pill = sc(28);
                let flow = chip_flow(&ws, rx - lx, sc(4)).0;
                for (k, o) in opts.iter().enumerate() {
                    let ccy = if tall {
                        x = lx + flow[k].0;
                        rc.top + sc(ROW) + sc(ROW - 8) / 2 + flow[k].1 as i32 * sc(ROW - 8)
                    } else {
                        cy
                    };
                    let pr = RECT { left: x, top: ccy - pill / 2, right: x + ws[k], bottom: ccy - pill / 2 + pill };
                    let on = *cur == Some(k);
                    let bg = if on { p.accent } else if hov == Some(Hit::Chip(i, k)) { mix(card, p.text, 0.12) } else { mix(card, p.text, 0.06) };
                    fill(dc, pr, bg, rr(14));
                    text(dc, o, pr, if on { on_accent() } else { p.text }, DT_CENTER);
                    hits.push((pr, Hit::Chip(i, k)));
                    x += ws[k] + sc(4);
                }
                if !tall {
                    rx -= ws.iter().sum::<i32>() + sc(4) * opts.len() as i32 + sc(12);
                }
            }
            Kind::Action => {
                SelectObject(dc, f_glyph);
                text(dc, "\u{E76C}", RECT { left: rx - sc(16), right: rx, ..rc }, p.dim, DT_RIGHT);
                rx -= sc(26);
            }
            Kind::Danger => label_c = i18n::style::BAD,
            Kind::Tip => {
                SelectObject(dc, f_glyph);
                text(dc, "\u{E82F}", RECT { left: rx - sc(20), right: rx, ..lr }, p.dim, DT_RIGHT); // a light bulb
                rx -= sc(30);
            }
            Kind::Head => {}
        }
        let hint = if r.confirm && ARMED.get() { t!("Нажмите ещё раз, чтобы подтвердить", "Click again to confirm", ja: "もう一度クリックして確定", pt: "Clique de novo para confirmar", zh: "再次点击以确认", es: "Haz clic otra vez para confirmar", de: "Zum Bestätigen erneut klicken", fr: "Cliquez à nouveau pour confirmer", tr: "Onaylamak için tekrar tıkla", tw: "再按一下以確認", ko: "한 번 더 눌러 확인") } else { r.hint.as_str() };
        let mut hint_w = 0;
        if is_tip {
            SelectObject(dc, f_small);
            text(dc, hint, RECT { left: lx, top: rc.top + sc(28), right: rx, bottom: rc.bottom - sc(8) }, p.dim, DT_LEFT);
        } else if !hint.is_empty() {
            SelectObject(dc, f_small);
            hint_w = text_size(dc, f_small, hint).0.min((rx - lx) / 2);
            text(dc, hint, RECT { left: rx - hint_w, right: rx, ..lr }, if hint == "BETA" { rgb(255, 59, 48) } else if r.confirm { i18n::style::BAD } else { p.dim }, DT_RIGHT);
            hint_w += sc(12);
        }
        // what the search found in the label, lit up behind its letters
        let lab = RECT { left: lx, right: rx - hint_w, ..lr };
        let lcy = (lr.top + lr.bottom) / 2;
        for &(a, b) in &r.marks {
            if a < b && b <= r.label.len() && r.label.is_char_boundary(a) && r.label.is_char_boundary(b) {
                let x0 = lx + text_size(dc, f_body, &r.label[..a]).0;
                let x1 = (lx + text_size(dc, f_body, &r.label[..b]).0).min(lab.right);
                if x0 < x1 {
                    fill(dc, RECT { left: x0 - sc(2), top: lcy - sc(11), right: x1 + sc(2), bottom: lcy + sc(11) }, mix(card, p.accent, 0.32), sc(5));
                }
            }
        }
        SelectObject(dc, f_body);
        text(dc, &r.label, lab, label_c, DT_LEFT);
        // a palette's colours after its label
        if !r.dots.is_empty() {
            let mut dx = lx + text_size(dc, f_body, &r.label).0 + sc(14);
            let d = sc(10);
            for &c in &r.dots {
                if dx + d > lab.right {
                    break;
                }
                fill(dc, RECT { left: dx, top: lcy - d / 2, right: dx + d, bottom: lcy + d / 2 }, c, d);
                dx += d + sc(4);
            }
        }
    }
    RestoreDC(dc, saved);
    TOPS.set(row_tops);
    // the full name of a section the list cuts short (or shows as an icon), in a bubble beside it
    if let Some((r, name)) = tip {
        SelectObject(dc, f_body);
        let (tw, _) = text_size(dc, f_body, name);
        let b = RECT { left: r.right + sc(10), top: r.top + sc(4), right: r.right + sc(10) + tw + sc(24), bottom: r.bottom - sc(4) };
        fill(dc, b, line, rr(10));
        fill(dc, RECT { left: b.left + 1, top: b.top + 1, right: b.right - 1, bottom: b.bottom - 1 }, mix(card, p.text, 0.08), rr(10));
        text(dc, name, b, p.text, DT_CENTER);
    }
    let top = sc(TOP + dy - 8); // rows scrolled under the title take no clicks
    hits.retain(|(r, h)| matches!(h, Hit::Side(_) | Hit::Full | Hit::Split | Hit::Search | Hit::Clear) || r.bottom > top);
    HITS.set(hits);
    BitBlt(wdc, 0, 0, cw, ch, dc, 0, 0, SRCCOPY);
    SelectObject(dc, of);
    for f in [f_body, f_title, f_small, f_head, f_glyph] {
        DeleteObject(f);
    }
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(h, &ps);
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16 & 0xFFFF) as i16 as i32);
    match msg {
        WM_PAINT => paint(h),
        WM_ERASEBKGND => return 1,
        WM_SIZE => {
            InvalidateRect(h, null(), 0);
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(lp as *mut MINMAXINFO);
            mm.ptMinTrackSize = POINT { x: sc(620), y: sc(420) };
        }
        WM_SETCURSOR if wp as HWND == h && (lp & 0xFFFF) as u32 == HTCLIENT => {
            let mut pt: POINT = zeroed();
            GetCursorPos(&mut pt);
            ScreenToClient(h, &mut pt);
            if SPLIT.get().is_some() || hit(pt.x, pt.y) == Some(Hit::Split) {
                SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
                return 1;
            }
            if hit(pt.x, pt.y) == Some(Hit::Search) {
                SetCursor(LoadCursorW(null_mut(), IDC_IBEAM));
                return 1;
            }
            return DefWindowProcW(h, msg, wp, lp);
        }
        WM_MOUSEMOVE if SPLIT.get().is_some() => {
            let lw = (client_w(h) as f32 / SCALE.get()) as i32;
            let to = split_to((x as f32 / SCALE.get()) as i32, lw);
            if SPLIT.replace(Some(to)) != Some(to) {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_LBUTTONUP if SPLIT.get().is_some() => {
            if let Some(w) = SPLIT.take() {
                crate::set_opt(Opt::SettingsSide, side_value(w, SIDE_FIT.get()));
            }
            ReleaseCapture();
            InvalidateRect(h, null(), 0);
        }
        WM_CAPTURECHANGED => {
            if let Some(w) = SPLIT.take() {
                crate::set_opt(Opt::SettingsSide, side_value(w, SIDE_FIT.get()));
                InvalidateRect(h, null(), 0);
            }
        }
        WM_MOUSEMOVE => {
            let mut te = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut te);
            let now = hit(x, y);
            if HOVER.replace(now) != now {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_MOUSELEAVE => {
            if HOVER.replace(None).is_some() {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_LBUTTONDOWN => {
            KEYS.set(false);
            let at = hit(x, y);
            if !matches!(at, Some(Hit::Search | Hit::Clear)) {
                SetFocus(h); // out of the search: the keys work the list and rows again
            }
            match at {
                Some(Hit::Search) => focus_search(h),
                Some(Hit::Clear) => {
                    clear_search();
                    SetFocus(EDIT.get());
                }
                Some(Hit::Side(s)) => {
                    // while searching: the section opens on its first result
                    let first = if searching() { shown_rows().iter().find_map(|r| r.src.filter(|src| src.0 == s).map(|src| src.1)) } else { None };
                    if searching() {
                        clear_search();
                    }
                    IN_SIDE.set(first.is_none());
                    goto(h, s);
                    if let Some(k) = first {
                        FOCUS.set(Some(k));
                        KEYS.set(true);
                        REVEAL.set(true);
                    }
                }
                Some(Hit::Row(i)) => {
                    IN_SIDE.set(false); FOCUS.set(Some(i));
                    activate(h, i, None);
                }
                Some(Hit::Chip(i, k)) => {
                    IN_SIDE.set(false); FOCUS.set(Some(i));
                    activate(h, i, Some(k));
                }
                Some(Hit::Full) => toggle_full(h),
                Some(Hit::Split) => {
                    // a second press on the edge soon after the first puts the list back to its usual width
                    let now = windows_sys::Win32::System::SystemInformation::GetTickCount();
                    if now.wrapping_sub(SPLIT_DOWN.replace(now)) <= GetDoubleClickTime() {
                        crate::set_opt(Opt::SettingsSide, 0);
                        SPLIT_DOWN.set(0);
                    } else {
                        let lw = (client_w(h) as f32 / SCALE.get()) as i32;
                        SPLIT.set(Some(side_w(lw)));
                        SetCapture(h);
                    }
                    InvalidateRect(h, null(), 0);
                }
                None => {}
            }
        }
        WM_MOUSEWHEEL => {
            let d = (wp >> 16) as i16 as i32;
            SCROLL.set((SCROLL.get() - d * ROW / 120 * 2).max(0)); // paint clamps the bottom end
            HOVER.set(None);
            InvalidateRect(h, null(), 0);
        }
        WM_KEYDOWN => key(h, wp as u16),
        // typing anywhere goes into the search
        WM_CHAR if wp > 32 && wp != 127 && !EDIT.get().is_null() && !(GetKeyState(VK_CONTROL as i32) < 0 && GetKeyState(VK_MENU as i32) >= 0) => {
            let e = EDIT.get();
            SetFocus(e);
            let n = GetWindowTextLengthW(e).max(0) as usize;
            SendMessageW(e, EM_SETSEL, n, n as LPARAM);
            SendMessageW(e, WM_CHAR, wp, lp);
        }
        WM_COMMAND if lp as HWND == EDIT.get() && !EDIT.get().is_null() && (wp >> 16) as u32 == EN_CHANGE => {
            let e = EDIT.get();
            let n = GetWindowTextLengthW(e).max(0) as usize;
            let mut buf = vec![0u16; n + 1];
            GetWindowTextW(e, buf.as_mut_ptr(), n as i32 + 1);
            QUERY.set(String::from_utf16_lossy(&buf[..n]));
            SCROLL.set(0); FOCUS.set(None); ARMED.set(false); HOVER.set(None);
            InvalidateRect(e, null(), 1); // the placeholder goes or comes back whole
            InvalidateRect(h, null(), 0);
        }
        WM_CTLCOLOREDIT if lp as HWND == EDIT.get() && !EDIT.get().is_null() => {
            let dc = wp as HDC;
            let bg = card();
            SetTextColor(dc, pal().text);
            SetBkColor(dc, bg);
            let (b, c) = EDIT_BRUSH.get();
            if !b.is_null() && c == bg {
                return b as LRESULT;
            }
            if !b.is_null() {
                DeleteObject(b);
            }
            let nb = CreateSolidBrush(bg);
            EDIT_BRUSH.set((nb, bg));
            return nb as LRESULT;
        }
        WM_DESTROY => {
            WIN.set(null_mut());
            crate::handoff::RECORDING.store(false, Relaxed); // nobody waits for a key any more
            EDIT.set(null_mut());
            QUERY.set(String::new());
            DeleteObject(EDIT_FONT.replace(null_mut()));
            let (b, _) = EDIT_BRUSH.replace((null_mut(), 0));
            if !b.is_null() {
                DeleteObject(b);
            }
            FULL.set(None);
            HITS.set(Vec::new());
        }
        m if m == i18n::style::msg() => {
            i18n::style::reload(); // the bar's own window procedure may not have run yet
            SetWindowTextW(h, wide(title()).as_ptr());
            frame(h);
            InvalidateRect(h, null(), 0);
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_skip_captions_and_stop_at_the_ends() {
        let live = [false, true, true, false, true];
        assert_eq!(step(&live, None, true), Some(1)); // the caption on top is skipped
        assert_eq!(step(&live, Some(2), true), Some(4));
        assert_eq!(step(&live, Some(4), true), Some(4)); // the last row stays
        assert_eq!(step(&live, Some(1), false), Some(1)); // so does the first
        assert_eq!(step(&live, None, false), Some(4));
        assert_eq!(step(&[false], None, true), None);
    }

    #[test]
    fn scrolling_keeps_the_focused_row_in_view() {
        let t = tops(&[ROW; 20]);
        assert_eq!(max_scroll(&t[..3], 600), 0);
        assert_eq!(max_scroll(&t, 600), TOP + ROW * 20 + 24 - 600);
        assert_eq!(keep_visible(0, t[2], 600), 0); // already in view
        let s = keep_visible(0, t[19], 600);
        assert!(TOP + ROW * 20 - s <= 600 && s > 0); // scrolled down just enough
        assert_eq!(keep_visible(s, t[0], 600), 0); // and back up for the first row
        // a tall row pushes the rest down
        let t = tops(&[ROW, 2 * ROW, ROW]);
        assert_eq!(t, [(0, ROW), (ROW, 2 * ROW), (3 * ROW, ROW)]);
        assert_eq!(max_scroll(&t, 100), TOP + 4 * ROW + 24 - 100);
    }

    #[test]
    fn a_click_on_a_chip_picks_the_chip_not_its_row() {
        let rc = |l, t, r, b| RECT { left: l, top: t, right: r, bottom: b };
        // the order paint() records them in: the side list, then each chip of a row, then the whole row on top
        let v = [(rc(0, 0, 100, 400), Hit::Side(0)), (rc(300, 10, 350, 30), Hit::Chip(2, 0)), (rc(360, 10, 410, 30), Hit::Chip(2, 1)), (rc(120, 0, 420, 40), Hit::Row(2)), (rc(120, 40, 420, 80), Hit::Row(3))];
        assert!(pick(&v, 380, 20) == Some(Hit::Chip(2, 1)));
        assert!(pick(&v, 310, 20) == Some(Hit::Chip(2, 0)));
        assert!(pick(&v, 200, 20) == Some(Hit::Row(2)), "beside the chips: the row");
        assert!(pick(&v, 355, 20) == Some(Hit::Row(2)), "the gap between two chips: the row");
        assert!(pick(&v, 200, 60) == Some(Hit::Row(3)));
        assert!(pick(&v, 50, 60) == Some(Hit::Side(0)));
        assert!(pick(&v, 500, 500).is_none());
    }

    #[test]
    fn every_section_has_a_title_and_rows() {
        assert_eq!(title(), "Настройки панели");
        for s in 0..sections().len() {
            assert!(unsafe { rows(s) }.iter().any(Row::live), "section {s} has nothing to change");
        }
    }

    #[test]
    fn rows_wrap_only_when_narrow_and_the_column_stays_readable() {
        assert!(!wraps(110, 400, 800), "wide: label and chips on one line");
        assert!(wraps(110, 400, 500), "narrow: chips under the label");
        assert_eq!(side_for(700, SIDE_W), RAIL_W, "a narrow window folds the list to icons");
        assert_eq!(side_for(900, SIDE_W), SIDE_W);
        let (l, r) = column(2560, SIDE_W);
        assert_eq!(r - l, CONTENT_MAX, "full screen: a centred column");
        assert_eq!(l - (SIDE_W + 28), 2560 - 28 - r);
        let (l, r) = column(840, SIDE_W);
        assert_eq!((l, r), (SIDE_W + 28, 840 - 28));
    }

    #[test]
    fn the_search_finds_rows_in_every_section_under_where_they_are() {
        let (v, counts) = unsafe { search_rows("Esc") };
        assert!(v.iter().any(|r| r.live() && r.src.is_some()), "something is found");
        assert!(v.first().is_some_and(|r| !r.live()), "results start with a caption");
        // a tip is found, and only by the search
        let (v, _) = unsafe { search_rows("Full screen") };
        assert!(v.iter().any(|r| matches!(r.kind, Kind::Tip)));
        assert!((0..sections().len()).all(|s| unsafe { rows(s) }.iter().all(|r| !matches!(r.kind, Kind::Tip))));
        assert_eq!(counts.len(), sections().len());
        let (v, counts) = unsafe { search_rows("qqqzzz") };
        assert!(v.is_empty() && counts.iter().all(|&c| c == 0));
    }

    #[test]
    fn chips_flow_over_lines() {
        let (pos, lines) = chip_flow(&[50, 50, 50, 50, 50], 160, 4);
        assert_eq!(lines, 2);
        assert_eq!(pos, [(0, 0), (54, 0), (108, 0), (0, 1), (54, 1)]);
        assert_eq!(chip_flow(&[300], 100, 4), (vec![(0, 0)], 1), "one too wide still gets a line");
        assert_eq!(chip_flow(&[], 100, 4).1, 0);
    }

    #[test]
    fn the_section_list_resizes_and_folds() {
        assert_eq!(side_for(1200, 320), 320, "the user's width");
        assert_eq!(side_for(1200, RAIL_W), RAIL_W, "folded by the user");
        assert_eq!(side_for(700, 320), RAIL_W, "the rows keep CONTENT_MIN: the list folds");
        assert_eq!(split_to(60, 1200), RAIL_W, "dragged under RAIL_SNAP: folds");
        assert_eq!(split_to(120, 1200), SIDE_MIN);
        assert_eq!(split_to(300, 1200), 300);
        assert_eq!(split_to(900, 1200), SIDE_MAX);
        assert_eq!(split_to(400, 800), 800 - CONTENT_MIN, "never leaves the rows less than CONTENT_MIN");
        assert_eq!(side_value(RAIL_W, 250), 1);
        assert_eq!(side_value(250, 250), 0, "the usual width writes no file");
        assert_eq!(side_value(300, 250), 300);
        assert_eq!(side_fit(160), 262, "the longest name whole, with its icon and a count");
        assert_eq!(side_fit(900), SIDE_MAX);
    }
}
