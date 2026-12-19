//! topbar: Start's own right-click menu, drawn inside Start like the rest of it: an app's (a pinned tile, an A-Z row, a
//! search result), a group heading's and the empty space's, with submenus (Move to group, Resize, Colour...). Start keeps
//! the focus and the keyboard while it is open: arrows, Enter, Esc. (Shares fly's items through `super::*`.)

use super::draw::{fill_alpha, inset};
use super::*;
use crate::start_pins::{AppRef, Dest, PinLayout, StartItem};

const ROW: i32 = 34;
const SEP: i32 = 9;
const HEAD: i32 = 54;
const PAD: i32 = 6;
const MENU_W: i32 = 276;
const SUB_W: i32 = 244;
const SWATCH_ROW: i32 = 42;
const SWATCH: i32 = 22;
const MARGIN: i32 = 8;
const OPEN_MS: f32 = 150.0;
const SHADOW: i32 = 24; // how far a panel's shadow reaches past it (logical px; it is drawn 19 out at most)
const INTENT_MS: u32 = 140; // a submenu opens (or goes) after the pointer rests this long on a row
/// A group with the theme's colour (no colour of its own) gets the accent dot.
pub(super) const THEME_DOT: u32 = u32::MAX;
/// What a rename typed into the search field is for, when it is a group's (`TILE_RENAME` holds an app's path otherwise).
const GROUP_MARK: &str = "\u{1}group\u{1}";

/// What a row does when picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cmd {
    Open,
    RunAs,
    Reveal,
    PinToggle,
    Rename,
    Size(TileSize),
    MoveTo(usize), // into the group at `items[_]`, at its end
    OutOfGroup,
    PinTo(usize), // pinned straight into that group
    Fold,
    FoldAll,
    UnfoldAll,
    RenameGroup,
    Color(Option<u32>),
    CustomColor,
    AllApps(u32),
    IconSize(u32),
    StartSettings,
    CopyPath,
    Properties,
}

/// The submenus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sub {
    Resize,
    MoveTo,
    PinTo,
    Colour,
    AllApps,
    Icons,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum RowKind {
    Cmd(Cmd),
    Sub(Sub),
    Sep,
    Swatches(Vec<u32>), // a row of colours to click; the row's `dot` is the one chosen now
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Row {
    pub(super) glyph: &'static str,
    pub(super) label: String,
    pub(super) kind: RowKind,
    pub(super) checked: bool,
    pub(super) enabled: bool,
    pub(super) dot: Option<u32>,         // a colour dot in place of the glyph (a group's colour)
    pub(super) shape: Option<TileSize>, // a tile's outline in place of the glyph (Resize)
}

impl Row {
    fn cmd(glyph: &'static str, label: &str, c: Cmd) -> Row {
        Row { glyph, label: label.to_string(), kind: RowKind::Cmd(c), checked: false, enabled: true, dot: None, shape: None }
    }
    fn sub(glyph: &'static str, label: &str, s: Sub) -> Row {
        Row { kind: RowKind::Sub(s), ..Row::cmd(glyph, label, Cmd::Open) }
    }
    fn sep() -> Row {
        Row { kind: RowKind::Sep, ..Row::cmd("", "", Cmd::Open) }
    }
    fn on(mut self, checked: bool) -> Row {
        self.checked = checked;
        self
    }
    fn off_if(mut self, off: bool) -> Row {
        self.enabled = !off;
        self
    }
    fn dot(mut self, c: Option<u32>) -> Row {
        self.dot = Some(c.unwrap_or(THEME_DOT));
        self
    }
    /// The keyboard can land on it.
    fn picks(&self) -> bool {
        self.enabled && matches!(self.kind, RowKind::Cmd(_) | RowKind::Sub(_))
    }
}

/// What was right-clicked.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Target {
    App { path: String, name: String, pinned: bool, store: bool },
    Group { item: usize, name: String, folded: bool },
    /// A file or folder found by a search.
    File { path: String, name: String, dir: bool },
    Empty,
}

/// What the rows depend on, read when the menu opens.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Facts {
    pub(super) groups: Vec<(usize, String, Option<u32>)>, // every group: its `items` index, name and colour
    pub(super) in_group: Option<usize>,                   // the app's group, if it is in one
    pub(super) size: TileSize,
    pub(super) all_page: u32,
    pub(super) icon_size: u32,
    pub(super) own: Option<u32>, // the group's own colour
    pub(super) palette: Vec<u32>,
}

fn t_open() -> &'static str {
    t!("Открыть", "Open", ja: "開く", pt: "Abrir", zh: "打开", es: "Abrir", de: "Öffnen", fr: "Ouvrir", tr: "Aç", tw: "開啟", ko: "열기")
}

/// The menu's rows for `t`.
pub(super) fn rows_for(t: &Target, f: &Facts) -> Vec<Row> {
    match t {
        Target::App { pinned, store, .. } => {
            let mut v = vec![Row::cmd("\u{E8A7}", t_open(), Cmd::Open)];
            if !store {
                // Store apps have no file to run elevated or to show in a folder
                v.push(Row::cmd("\u{E7EF}", t!("Запуск от имени администратора", "Run as administrator", ja: "管理者として実行", pt: "Executar como administrador", zh: "以管理员身份运行", es: "Ejecutar como administrador", de: "Als Administrator ausführen", fr: "Exécuter en tant qu’administrateur", tr: "Yönetici olarak çalıştır", tw: "以系統管理員身分執行", ko: "관리자 권한으로 실행"), Cmd::RunAs));
                v.push(Row::cmd("\u{ED25}", t!("Расположение файла", "Open file location", ja: "ファイルの場所を開く", pt: "Abrir local do arquivo", zh: "打开文件所在位置", es: "Abrir ubicación del archivo", de: "Dateispeicherort öffnen", fr: "Ouvrir l’emplacement du fichier", tr: "Dosya konumunu aç", tw: "開啟檔案位置"), Cmd::Reveal));
            }
            v.push(Row::sep());
            if *pinned {
                v.push(Row::cmd("\u{E77A}", t!("Убрать из Пуска", "Remove from Start", ja: "スタートから削除", pt: "Remover do Iniciar", zh: "从开始菜单移除", es: "Quitar de Inicio", de: "Aus Start entfernen", fr: "Retirer de Démarrer", tr: "Başlat'tan kaldır", tw: "從開始功能表移除"), Cmd::PinToggle));
                let somewhere = f.groups.iter().any(|g| Some(g.0) != f.in_group) || f.in_group.is_some();
                v.push(Row::sub("\u{E8DE}", t!("Переместить в группу", "Move to group", ja: "グループに移動", pt: "Mover para o grupo", zh: "移动到分组", es: "Mover al grupo", de: "In Gruppe verschieben", fr: "Déplacer vers le groupe"), Sub::MoveTo).off_if(!somewhere));
                v.push(Row::sub("\u{E740}", t!("Размер", "Resize", ja: "サイズ変更", pt: "Redimensionar", zh: "调整大小", es: "Cambiar tamaño", de: "Größe ändern", fr: "Redimensionner"), Sub::Resize));
                v.push(Row::cmd("\u{E8AC}", t!("Переименовать", "Rename", ja: "名前の変更", pt: "Renomear", zh: "重命名", es: "Cambiar nombre", de: "Umbenennen", fr: "Renommer"), Cmd::Rename));
            } else {
                v.push(Row::cmd("\u{E718}", t!("Добавить в Пуск", "Pin to Start", ja: "スタートにピン留め", pt: "Fixar no Iniciar", zh: "固定到开始菜单", es: "Anclar a Inicio", de: "An Start anheften", fr: "Épingler à Démarrer", tr: "Başlat'a sabitle", tw: "釘選到開始功能表", ko: "시작 메뉴에 고정"), Cmd::PinToggle));
                v.push(Row::sub("\u{E8F4}", t!("Закрепить в группе", "Pin to group", ja: "グループにピン留め", pt: "Fixar no grupo", zh: "固定到分组", es: "Anclar al grupo", de: "An Gruppe anheften", fr: "Épingler au groupe"), Sub::PinTo).off_if(f.groups.is_empty()));
            }
            v
        }
        Target::Group { folded, .. } => vec![
            if *folded {
                Row::cmd("\u{E70D}", t!("Развернуть", "Expand", ja: "展開", pt: "Expandir", zh: "展开", es: "Expandir", de: "Aufklappen", fr: "Développer"), Cmd::Fold)
            } else {
                Row::cmd("\u{E70E}", t!("Свернуть", "Collapse", ja: "折りたたむ", pt: "Recolher", zh: "折叠", es: "Contraer", de: "Zuklappen", fr: "Réduire"), Cmd::Fold)
            },
            Row::cmd("\u{E971}", t!("Свернуть все группы", "Collapse all groups", ja: "すべてのグループを折りたたむ", pt: "Recolher todos os grupos", zh: "折叠所有分组", es: "Contraer todos los grupos", de: "Alle Gruppen zuklappen", fr: "Réduire tous les groupes"), Cmd::FoldAll),
            Row::cmd("\u{E972}", t!("Развернуть все группы", "Expand all groups", ja: "すべてのグループを展開", pt: "Expandir todos os grupos", zh: "展开所有分组", es: "Expandir todos los grupos", de: "Alle Gruppen aufklappen", fr: "Développer tous les groupes"), Cmd::UnfoldAll),
            Row::sep(),
            Row::cmd("\u{E8AC}", t!("Переименовать группу", "Rename group", ja: "グループ名の変更", pt: "Renomear grupo", zh: "重命名分组", es: "Cambiar nombre del grupo", de: "Gruppe umbenennen", fr: "Renommer le groupe"), Cmd::RenameGroup),
            Row::sub("\u{E790}", t!("Цвет", "Colour", ja: "色", pt: "Cor", zh: "颜色", es: "Color", de: "Farbe", fr: "Couleur"), Sub::Colour),
        ],
        Target::File { path, .. } => vec![
            Row::cmd("\u{E8A7}", t_open(), Cmd::Open),
            Row::cmd("\u{ED25}", t!("Расположение файла", "Open file location", ja: "ファイルの場所を開く", pt: "Abrir local do arquivo", zh: "打开文件所在位置", es: "Abrir ubicación del archivo", de: "Dateispeicherort öffnen", fr: "Ouvrir l’emplacement du fichier", tr: "Dosya konumunu aç", tw: "開啟檔案位置"), Cmd::Reveal),
            Row::cmd("\u{E8C8}", t!("Копировать путь", "Copy path", ja: "パスのコピー", pt: "Copiar caminho", zh: "复制路径", es: "Copiar ruta de acceso", de: "Pfad kopieren", fr: "Copier le chemin d’accès"), Cmd::CopyPath),
            Row::sep(),
            if start_pinned(path) {
                Row::cmd("\u{E77A}", t!("Убрать из Пуска", "Remove from Start", ja: "スタートから削除", pt: "Remover do Iniciar", zh: "从开始菜单移除", es: "Quitar de Inicio", de: "Aus Start entfernen", fr: "Retirer de Démarrer", tr: "Başlat'tan kaldır", tw: "從開始功能表移除"), Cmd::PinToggle)
            } else {
                Row::cmd("\u{E718}", t!("Добавить в Пуск", "Pin to Start", ja: "スタートにピン留め", pt: "Fixar no Iniciar", zh: "固定到开始菜单", es: "Anclar a Inicio", de: "An Start anheften", fr: "Épingler à Démarrer", tr: "Başlat'a sabitle", tw: "釘選到開始功能表", ko: "시작 메뉴에 고정"), Cmd::PinToggle)
            },
            Row::cmd("\u{E946}", t!("Свойства", "Properties", ja: "プロパティ", pt: "Propriedades", zh: "属性", es: "Propiedades", de: "Eigenschaften", fr: "Propriétés"), Cmd::Properties),
        ],
        Target::Empty => vec![
            Row::cmd("\u{E971}", t!("Свернуть все группы", "Collapse all groups", ja: "すべてのグループを折りたたむ", pt: "Recolher todos os grupos", zh: "折叠所有分组", es: "Contraer todos los grupos", de: "Alle Gruppen zuklappen", fr: "Réduire tous les groupes"), Cmd::FoldAll).off_if(f.groups.is_empty()),
            Row::cmd("\u{E972}", t!("Развернуть все группы", "Expand all groups", ja: "すべてのグループを展開", pt: "Expandir todos os grupos", zh: "展开所有分组", es: "Expandir todos los grupos", de: "Alle Gruppen aufklappen", fr: "Développer tous les groupes"), Cmd::UnfoldAll).off_if(f.groups.is_empty()),
            Row::sep(),
            Row::sub("\u{E71D}", t!("Список всех приложений", "All apps list", ja: "すべてのアプリの一覧", pt: "Lista de todos os apps", zh: "所有应用列表", es: "Lista de todas las aplicaciones", de: "Liste aller Apps", fr: "Liste de toutes les applications"), Sub::AllApps),
            Row::sub("\u{E80A}", t!("Значки на плитках", "Icons on tiles", ja: "タイルのアイコン", pt: "Ícones nos blocos", zh: "磁贴图标", es: "Iconos en los mosaicos", de: "Symbole auf Kacheln", fr: "Icônes des vignettes"), Sub::Icons),
            Row::sep(),
            Row::cmd("\u{E713}", t!("Параметры Пуска…", "Start settings…", ja: "スタートの設定…", pt: "Configurações do Iniciar…", zh: "开始菜单设置…", es: "Configuración de Inicio…", de: "Start-Einstellungen …", fr: "Paramètres de Démarrer…"), Cmd::StartSettings),
        ],
    }
}

/// A submenu's rows.
pub(super) fn sub_rows(s: Sub, f: &Facts) -> Vec<Row> {
    let groups = |c: fn(usize) -> Cmd| -> Vec<Row> {
        f.groups.iter().map(|(i, name, colour)| Row::cmd("", name, c(*i)).dot(*colour).on(Some(*i) == f.in_group).off_if(Some(*i) == f.in_group)).collect()
    };
    match s {
        Sub::Resize => {
            let names = [
                t!("Маленький", "Small", ja: "小", pt: "Pequeno", zh: "小", es: "Pequeño", de: "Klein", fr: "Petite"),
                t!("Средний", "Medium", ja: "中", pt: "Médio", zh: "中", es: "Mediano", de: "Mittel", fr: "Moyenne"),
                t!("Широкий", "Wide", ja: "横長", pt: "Largo", zh: "宽", es: "Ancho", de: "Breit", fr: "Large"),
                t!("Большой", "Large", ja: "大", pt: "Grande", zh: "大", es: "Grande", de: "Groß", fr: "Grande"),
            ];
            TileSize::ALL.iter().zip(names).map(|(&z, n)| Row { shape: Some(z), ..Row::cmd("", n, Cmd::Size(z)).on(z == f.size) }).collect()
        }
        Sub::MoveTo => {
            let mut v = groups(Cmd::MoveTo);
            if f.in_group.is_some() {
                v.push(Row::sep());
                v.push(Row::cmd("\u{E7A7}", t!("Убрать из группы", "Out of the group", ja: "グループから外す", pt: "Tirar do grupo", zh: "移出分组", es: "Sacar del grupo", de: "Aus der Gruppe nehmen", fr: "Sortir du groupe"), Cmd::OutOfGroup));
            }
            v
        }
        Sub::PinTo => groups(Cmd::PinTo),
        Sub::Colour => vec![
            Row::cmd("\u{E771}", t!("Цвет темы", "Theme colour", ja: "テーマの色", pt: "Cor do tema", zh: "主题颜色", es: "Color del tema", de: "Designfarbe", fr: "Couleur du thème"), Cmd::Color(None)).on(f.own.is_none()),
            Row { kind: RowKind::Swatches(f.palette.clone()), dot: f.own, ..Row::sep() },
            Row::sep(),
            Row::cmd("\u{EF3C}", t!("Другой цвет…", "Custom colour…", ja: "カスタムの色…", pt: "Cor personalizada…", zh: "自定义颜色…", es: "Color personalizado…", de: "Eigene Farbe…", fr: "Couleur personnalisée…"), Cmd::CustomColor).on(f.own.is_some_and(|c| !f.palette.contains(&c))),
        ],
        Sub::AllApps => [
            (0u32, t!("Под закреплёнными", "Below the pins", ja: "ピン留めの下")),
            (1, t!("На своей странице", "On its own page", ja: "別のページ")),
            (2, t!("Колонкой слева", "Column at the left", ja: "左の列")),
        ]
        .into_iter()
        .map(|(v, n)| Row::cmd("", n, Cmd::AllApps(v)).on(f.all_page == v))
        .collect(),
        Sub::Icons => [
            (1u32, t!("Мелкие · 24", "Small · 24", ja: "小 · 24")),
            (0, t!("Обычные · 32", "Normal · 32", ja: "標準 · 32")),
            (2, t!("Крупные · 40", "Large · 40", ja: "大 · 40")),
            (3, t!("Очень крупные · 48", "Extra large · 48", ja: "特大 · 48")),
            (4, t!("Огромные · 64", "Huge · 64", ja: "最大 · 64")),
        ]
        .into_iter()
        .map(|(v, n)| Row::cmd("", n, Cmd::IconSize(v)).on(f.icon_size == v))
        .collect(),
    }
}

pub(super) fn row_h(r: &Row) -> i32 {
    match r.kind {
        RowKind::Sep => SEP,
        RowKind::Swatches(_) => SWATCH_ROW,
        _ => ROW,
    }
}

/// A panel's full height: its header (0 for none) and rows between the paddings.
pub(super) fn content_h(head: i32, rows: &[Row]) -> i32 {
    2 * PAD + head + rows.iter().map(row_h).sum::<i32>()
}

/// Row `i`'s top inside its panel.
pub(super) fn row_top(head: i32, rows: &[Row], i: usize) -> i32 {
    PAD + head + rows[..i.min(rows.len())].iter().map(row_h).sum::<i32>()
}

fn sized(left: i32, top: i32, w: i32, h: i32) -> RECT {
    RECT { left, top, right: left + w, bottom: top + h }
}

/// Where a panel of `size` opens for a click at `at` inside `b` (logical px): right of and below the pointer, else on
/// its other side, else as close as it fits. A panel taller than `b` is cut to it (its rows then scroll).
pub(super) fn place_menu(at: (i32, i32), size: (i32, i32), b: RECT) -> RECT {
    let (w, h) = (size.0, size.1.min(b.bottom - b.top - 2 * MARGIN));
    let x = if at.0 + w <= b.right - MARGIN { at.0 } else { (at.0 - w).max(b.left + MARGIN) };
    let y = if at.1 + h <= b.bottom - MARGIN {
        at.1
    } else if at.1 - h >= b.top + MARGIN {
        at.1 - h
    } else {
        (b.bottom - MARGIN - h).max(b.top + MARGIN)
    };
    sized(x, y, w, h)
}

/// A submenu beside the row at `row_top` of panel `parent`: on its right, else its left, else over it.
pub(super) fn place_sub(parent: RECT, row_top: i32, size: (i32, i32), b: RECT) -> RECT {
    let (w, h) = (size.0, size.1.min(b.bottom - b.top - 2 * MARGIN));
    let x = if parent.right - 4 + w <= b.right - MARGIN {
        parent.right - 4
    } else if parent.left + 4 - w >= b.left + MARGIN {
        parent.left + 4 - w
    } else {
        (b.right - MARGIN - w).max(b.left + MARGIN)
    };
    let y = (row_top - PAD).min(b.bottom - MARGIN - h).max(b.top + MARGIN);
    sized(x, y, w, h)
}

/// The next row the keyboard lands on from `from`, down or up, round the end (None: no row can be picked).
pub(super) fn step(rows: &[Row], from: Option<usize>, down: bool) -> Option<usize> {
    let n = rows.len();
    if n == 0 {
        return None;
    }
    let mut i = from.unwrap_or(if down { n - 1 } else { 0 });
    for _ in 0..n {
        i = if down { (i + 1) % n } else { (i + n - 1) % n };
        if rows[i].picks() {
            return Some(i);
        }
    }
    None
}

/// The colour cells of a Swatches row at `row` (logical px).
pub(super) fn swatch_cells(row: RECT, n: usize) -> Vec<RECT> {
    let top = (row.top + row.bottom - SWATCH) / 2;
    (0..n as i32).map(|k| sized(row.left + 12 + k * (SWATCH + 6), top, SWATCH, SWATCH)).collect()
}

/// Where `path` is among the pins.
pub(super) fn locate(layout: &PinLayout, path: &str) -> Option<AppRef> {
    layout.items.iter().enumerate().find_map(|(i, it)| match it {
        StartItem::App(p) if p.eq_ignore_ascii_case(path) => Some(AppRef::Loose(i)),
        StartItem::Group { apps, .. } => apps.iter().position(|p| p.eq_ignore_ascii_case(path)).map(|m| AppRef::Member(i, m)),
        _ => None,
    })
}

fn group_len(layout: &PinLayout, g: usize) -> usize {
    match layout.items.get(g) {
        Some(StartItem::Group { apps, .. }) => apps.len(),
        _ => 0,
    }
}

/// The search field's rename, for group `item` now called `name` (`TILE_RENAME`'s path).
pub(super) fn group_rename_key(item: usize, name: &str) -> String {
    format!("{GROUP_MARK}{item}\u{1}{name}")
}

/// (item, name) when a rename in the search field is a group's.
pub(super) fn group_rename_of(key: &str) -> Option<(usize, String)> {
    let rest = key.strip_prefix(GROUP_MARK)?;
    let (item, name) = rest.split_once('\u{1}')?;
    Some((item.parse().ok()?, name.to_string()))
}

// ---------- the open menu ----------

pub(super) struct Panel {
    pub(super) rows: Vec<Row>,
    pub(super) rect: RECT, // logical px in Start
    pub(super) head: i32,
    pub(super) scroll: i32,
    pub(super) sel: Option<usize>, // the row the keyboard (or the pointer) is on
    pub(super) t0: u64,
    pub(super) up: bool, // opened above the pointer: it unrolls upwards
}

impl Panel {
    fn new(rows: Vec<Row>, rect: RECT, head: i32, up: bool) -> Panel {
        Panel { rows, rect, head, scroll: 0, sel: None, t0: unsafe { now_ms() }, up }
    }
    fn max_scroll(&self) -> i32 {
        (content_h(self.head, &self.rows) - (self.rect.bottom - self.rect.top)).max(0)
    }
    /// Row `i` where it shows now (logical px), the scroll taken off.
    fn row_rect(&self, i: usize) -> RECT {
        let t = self.rect.top + row_top(self.head, &self.rows, i) - self.scroll;
        RECT { left: self.rect.left + PAD, top: t, right: self.rect.right - PAD, bottom: t + row_h(&self.rows[i]) }
    }
    /// Scrolls just enough for row `i` to show.
    fn reveal(&mut self, i: usize) {
        let r = self.row_rect(i);
        if r.top < self.rect.top + PAD {
            self.scroll -= self.rect.top + PAD - r.top;
        } else if r.bottom > self.rect.bottom - PAD {
            self.scroll += r.bottom - (self.rect.bottom - PAD);
        }
        self.scroll = self.scroll.clamp(0, self.max_scroll());
    }
}

pub(super) struct Menu {
    pub(super) target: Target,
    pub(super) facts: Facts,
    pub(super) main: Panel,
    pub(super) sub: Option<(Sub, usize, Panel)>, // the submenu, the main row it hangs from, its panel
    pub(super) focus_sub: bool,                  // the keyboard works in the submenu
    pub(super) intent: Option<usize>,            // the main row the pointer rests on (timer 8 acts on it)
}

thread_local! {
    pub(super) static MENU: RefCell<Option<Menu>> = const { RefCell::new(None) };
}

pub(super) fn menu_open() -> bool {
    MENU.with_borrow(|m| m.is_some())
}

pub(super) fn close_menu() {
    MENU.set(None);
}

fn bounds() -> RECT {
    let (w, h) = size(Kind::Start);
    RECT { left: 0, top: 0, right: w, bottom: h }
}

/// The facts the rows of `t` depend on, as they are now.
fn facts_now(t: &Target) -> Facts {
    let layout = PIN_LAYOUT.lock().unwrap().clone();
    let mut groups = Vec::new();
    for (i, it) in layout.items.iter().enumerate() {
        if let StartItem::Group { name, .. } = it {
            groups.push((i, name.clone(), group_color(name, groups.len())));
        }
    }
    let (in_group, size) = match t {
        Target::App { path, .. } => (
            match locate(&layout, path) {
                Some(AppRef::Member(g, _)) => Some(g),
                _ => None,
            },
            tile_size(path),
        ),
        _ => (None, TileSize::Medium),
    };
    Facts {
        groups,
        in_group,
        size,
        all_page: crate::opt(crate::Opt::StartAllPage),
        icon_size: crate::opt(crate::Opt::StartIconSize),
        own: if let Target::Group { name, .. } = t { own_color(name) } else { None },
        palette: card_palette().unwrap_or(&crate::color::PALETTES[0]).colors.to_vec(),
    }
}

/// Opens the menu for `t` at `at` (logical px in Start); one already open goes.
pub(super) unsafe fn open_menu(hw: HWND, t: Target, at: (i32, i32)) {
    let facts = facts_now(&t);
    let rows = rows_for(&t, &facts);
    let head = if t == Target::Empty { 0 } else { HEAD };
    let rect = place_menu(at, (MENU_W, content_h(head, &rows)), bounds());
    let up = rect.bottom <= at.1;
    MENU.set(Some(Menu { target: t, facts, main: Panel::new(rows, rect, head, up), sub: None, focus_sub: false, intent: None }));
    if !hw.is_null() {
        KillTimer(hw, 8);
        InvalidateRect(hw, null(), 0);
    }
}

/// Opens the submenu of main row `row` (no-op when it has none or it is off); `keys`: the keyboard goes into it.
fn open_sub(m: &mut Menu, row: usize, keys: bool) {
    let Some(RowKind::Sub(s)) = m.main.rows.get(row).filter(|r| r.enabled).map(|r| r.kind.clone()) else { return };
    if !matches!(&m.sub, Some((_, r, _)) if *r == row) {
        let rows = sub_rows(s, &m.facts);
        let rect = place_sub(m.main.rect, m.main.row_rect(row).top, (SUB_W, content_h(0, &rows)), bounds());
        m.sub = Some((s, row, Panel::new(rows, rect, 0, false)));
    }
    m.main.sel = Some(row);
    m.focus_sub = keys;
    if let (true, Some((_, _, p))) = (keys, m.sub.as_mut()) {
        p.sel = step(&p.rows, None, true);
    }
}

/// The menu's panels with their shadows (client px): what a hover in it changes.
pub(super) fn menu_places() -> Vec<RECT> {
    MENU.with_borrow(|m| {
        let Some(m) = m.as_ref() else { return Vec::new() };
        std::iter::once(&m.main).chain(m.sub.as_ref().map(|s| &s.2)).map(|p| inset(r(p.rect.left, p.rect.top, p.rect.right, p.rect.bottom), -sc(SHADOW))).collect()
    })
}

/// The menu's hit rectangles (client px): a backdrop over all of Start first, so a click beside it only closes it.
pub(super) fn menu_rects() -> Vec<(RECT, Act)> {
    MENU.with_borrow(|m| {
        let Some(m) = m.as_ref() else { return Vec::new() };
        let (w, h) = size(Kind::Start);
        let mut v = vec![(r(0, 0, w, h), Act::SMenuOff)];
        let mut panel = |lvl: u8, p: &Panel| {
            v.push((r(p.rect.left, p.rect.top, p.rect.right, p.rect.bottom), Act::SMenu(lvl, u16::MAX, 0)));
            for (i, row) in p.rows.iter().enumerate() {
                let rr = p.row_rect(i);
                if rr.bottom <= p.rect.top || rr.top >= p.rect.bottom {
                    continue;
                }
                let i = i as u16;
                match &row.kind {
                    RowKind::Sep => {}
                    RowKind::Swatches(cs) => {
                        for (k, c) in swatch_cells(rr, cs.len()).into_iter().enumerate() {
                            v.push((r(c.left - 3, c.top - 3, c.right + 3, c.bottom + 3), Act::SMenu(lvl, i, k as u8 + 1)));
                        }
                    }
                    _ => v.push((r(rr.left, rr.top, rr.right, rr.bottom), Act::SMenu(lvl, i, 0))),
                }
            }
        };
        panel(0, &m.main);
        if let Some((_, _, p)) = &m.sub {
            panel(1, p);
        }
        v
    })
}

/// A click while the menu is open. true: Start closes (an app was opened).
pub(super) unsafe fn menu_click(hw: HWND, a: Option<Act>) -> bool {
    match a {
        Some(Act::SMenu(lvl, row, cell)) => pick(hw, lvl, row as usize, cell),
        Some(_) | None => {
            close_menu();
            false
        }
    }
}

/// Picks row `row` of panel `lvl` (cell > 0: a colour of a Swatches row).
unsafe fn pick(hw: HWND, lvl: u8, row: usize, cell: u8) -> bool {
    enum Then {
        Nothing,
        Run(Target, Cmd),
    }
    let then = MENU.with_borrow_mut(|m| {
        let Some(m) = m.as_mut() else { return Then::Nothing };
        let rows = if lvl == 0 { &m.main.rows } else if let Some((_, _, p)) = &m.sub { &p.rows } else { return Then::Nothing };
        let Some(r) = rows.get(row).filter(|r| r.enabled).cloned() else { return Then::Nothing };
        match r.kind {
            RowKind::Sub(_) if lvl == 0 => {
                open_sub(m, row, false);
                Then::Nothing
            }
            RowKind::Cmd(c) => Then::Run(m.target.clone(), c),
            RowKind::Swatches(cs) => match cs.get((cell as usize).wrapping_sub(1)) {
                Some(&c) => Then::Run(m.target.clone(), Cmd::Color(Some(c))),
                None => Then::Nothing,
            },
            _ => Then::Nothing,
        }
    });
    InvalidateRect(hw, null(), 0);
    match then {
        Then::Nothing => false,
        Then::Run(t, c) => {
            close_menu();
            run(hw, &t, c)
        }
    }
}

/// The pointer moved: the row under it is the menu's (and, after a rest, its submenu opens or goes).
pub(super) unsafe fn menu_hover(hw: HWND) {
    let over = OVER.get();
    MENU.with_borrow_mut(|m| {
        let Some(m) = m.as_mut() else { return };
        match over {
            Some(Act::SMenu(0, row, _)) if (row as usize) < m.main.rows.len() => {
                let row = row as usize;
                if m.main.rows[row].picks() {
                    m.main.sel = Some(row);
                }
                m.focus_sub = false;
                let hangs_here = matches!(&m.sub, Some((_, r, _)) if *r == row);
                let wants = matches!(m.main.rows[row].kind, RowKind::Sub(_)) || m.sub.is_some();
                if !hangs_here && wants && m.intent != Some(row) {
                    m.intent = Some(row);
                    SetTimer(hw, 8, INTENT_MS, None);
                } else if hangs_here {
                    m.intent = None;
                }
            }
            Some(Act::SMenu(1, row, _)) => {
                m.intent = None;
                if let Some((_, _, p)) = m.sub.as_mut() {
                    if p.rows.get(row as usize).is_some_and(Row::picks) {
                        p.sel = Some(row as usize);
                    }
                }
            }
            _ => {}
        }
    });
}

/// Timer 8: the pointer rested on a main row: its submenu opens, or the open one goes.
pub(super) unsafe fn menu_timer(hw: HWND) {
    KillTimer(hw, 8);
    let over = OVER.get();
    MENU.with_borrow_mut(|m| {
        let Some(m) = m.as_mut() else { return };
        let Some(row) = m.intent.take() else { return };
        if over != Some(Act::SMenu(0, row as u16, 0)) {
            return; // it moved on
        }
        if matches!(m.main.rows[row].kind, RowKind::Sub(_)) {
            open_sub(m, row, false);
        } else {
            m.sub = None;
        }
    });
    InvalidateRect(hw, null(), 0);
}

/// A key while the menu is open (WM_KEYDOWN): arrows, Home, End. Every key stays in the menu.
pub(super) unsafe fn menu_key(hw: HWND, vk: u16) {
    MENU.with_borrow_mut(|m| {
        let Some(m) = m.as_mut() else { return };
        let in_sub = m.focus_sub && m.sub.is_some();
        match vk {
            VK_UP | VK_DOWN | VK_HOME | VK_END => {
                let p = if in_sub { &mut m.sub.as_mut().unwrap().2 } else { &mut m.main };
                p.sel = match vk {
                    VK_HOME => step(&p.rows, None, true),
                    VK_END => step(&p.rows, None, false),
                    _ => step(&p.rows, p.sel, vk == VK_DOWN),
                };
                if let Some(i) = p.sel {
                    p.reveal(i);
                }
                if !in_sub {
                    m.sub = None; // moving in the main menu closes the submenu, as Windows' does
                }
            }
            VK_RIGHT if !in_sub => {
                if let Some(row) = m.main.sel {
                    open_sub(m, row, true);
                }
            }
            VK_LEFT if in_sub => {
                m.sub = None;
                m.focus_sub = false;
            }
            _ => {}
        }
    });
    InvalidateRect(hw, null(), 0);
}

/// A character while the menu is open (WM_CHAR): Enter and Space pick, Esc closes the submenu, then the menu; the rest
/// is swallowed (it would type into the search). true: Start closes.
pub(super) unsafe fn menu_char(hw: HWND, c: u32) -> bool {
    InvalidateRect(hw, null(), 0);
    match c {
        27 => {
            MENU.with_borrow_mut(|m| match m.as_mut() {
                Some(mm) if mm.sub.is_some() => {
                    mm.sub = None;
                    mm.focus_sub = false;
                }
                _ => *m = None,
            });
            false
        }
        13 | 32 => {
            let (lvl, row) = MENU.with_borrow(|m| match m.as_ref() {
                Some(m) if m.focus_sub => (1, m.sub.as_ref().and_then(|s| s.2.sel)),
                Some(m) => (0, m.main.sel),
                None => (0, None),
            });
            match row {
                Some(row) => {
                    // a submenu row picked with the keyboard opens with the keyboard in it
                    let opens = lvl == 0 && MENU.with_borrow(|m| m.as_ref().is_some_and(|m| matches!(m.main.rows[row].kind, RowKind::Sub(_))));
                    if opens {
                        MENU.with_borrow_mut(|m| if let Some(m) = m.as_mut() { open_sub(m, row, true) });
                        false
                    } else {
                        pick(hw, lvl, row, 0)
                    }
                }
                None => false,
            }
        }
        _ => false,
    }
}

/// The wheel while the menu is open: a panel taller than Start scrolls under the pointer; anywhere else it closes.
pub(super) unsafe fn menu_wheel(hw: HWND, up: bool, pt: (i32, i32)) {
    let inside = |p: &Panel| pt.0 >= p.rect.left && pt.0 < p.rect.right && pt.1 >= p.rect.top && pt.1 < p.rect.bottom;
    MENU.with_borrow_mut(|m| {
        let Some(mm) = m.as_mut() else { return };
        let p = match mm.sub.as_mut() {
            Some((_, _, p)) if inside(p) => Some(p),
            _ if inside(&mm.main) => Some(&mut mm.main),
            _ => None,
        };
        match p {
            Some(p) => p.scroll = (p.scroll + if up { -ROW * 2 } else { ROW * 2 }).clamp(0, p.max_scroll()),
            None => *m = None,
        }
    });
    InvalidateRect(hw, null(), 0);
}

/// What a right-click on `a` (logical y `y`) opens the menu for: an app, a group heading, or Start's empty space.
pub(super) fn target_of(a: Option<Act>, y: i32) -> Option<Target> {
    let app = |path: String| {
        let name = APPS.lock().map(|apps| app_name_for_path(&apps, &path)).unwrap_or_default();
        let store = path.starts_with("shell:");
        Target::App { pinned: start_pinned(&path), store, name, path }
    };
    match a {
        Some(Act::App(i)) => {
            let ai = *filtered().get(i)?;
            let (path, is_group) = APPS.lock().ok()?.get(ai).map(|a| (a.path_str.clone(), a.is_group))?;
            (!is_group).then(|| app(path))
        }
        Some(Act::PinSlot(slot)) => pin_slots().get(slot).cloned().map(app),
        Some(Act::PinItem(idx)) => match PIN_LAYOUT.lock().unwrap().items.get(idx).cloned()? {
            StartItem::App(p) => Some(app(p)),
            StartItem::Group { name, .. } => Some(Target::Group { item: idx, folded: is_collapsed(&name), name }),
        },
        Some(Act::PinGroupMember(m)) => {
            let og = OPEN_PIN_GROUP.get()?;
            let path = match PIN_LAYOUT.lock().unwrap().items.get(og.idx)? {
                StartItem::Group { apps, .. } => apps.get(m).cloned()?,
                _ => return None,
            };
            Some(app(path))
        }
        Some(Act::GroupHead(item)) => match PIN_LAYOUT.lock().unwrap().items.get(item)? {
            StartItem::Group { name, .. } => Some(Target::Group { item, folded: is_collapsed(name), name: name.clone() }),
            _ => None,
        },
        Some(Act::File(i)) => {
            let sh = crate::fly::files::shown();
            let h = crate::fly::files::file_rows(&sh).get(i).map(|h| (*h).clone())?;
            Some(Target::File { path: h.path, name: h.name, dir: h.dir })
        }
        Some(Act::Power(_) | Act::Keyboard | Act::Store | Act::AllPage | Act::More(_)) => None,
        _ if y >= list_y() && y < start_vp_bottom() => Some(Target::Empty),
        _ => None,
    }
}

/// Shift+F10 or the menu key: the menu of the app or tile the keyboard is on, under it.
pub(super) unsafe fn open_for_selection(hw: HWND) {
    let w = size(Kind::Start).0;
    let layout = start_layout(w);
    let sel = SEL.get();
    let spot = layout.nodes.iter().find_map(|n| match *n {
        StartNode::SectionTile { slot, left, bottom, .. } if sections_mode() && slot == sel => Some((Act::PinSlot(slot), left + 12, bottom - SCROLL_Y.get())),
        StartNode::AppRow { idx, left, bottom, .. } if sel >= layout.pin_count && idx == sel - layout.pin_count => Some((Act::App(idx), left + 12, bottom - pane_sy(layout.split, left))),
        StartNode::FileRow { fi, left, bottom, .. } if sel >= layout.pin_count + layout.app_count && fi == sel - layout.pin_count - layout.app_count => Some((Act::File(fi), left + 12, bottom - SCROLL_Y.get())),
        _ => None,
    });
    let (target, at) = match spot {
        Some((a, x, y)) => (target_of(Some(a), y + list_y()), (x, y + list_y())),
        None => (Some(Target::Empty), (w / 2 - MENU_W / 2, list_y() + 12)),
    };
    if let Some(t) = target {
        open_menu(hw, t, at);
    }
}

// ---------- what the rows do ----------

/// Runs `c` for `t`. true: Start closes (an app was opened).
unsafe fn run(hw: HWND, t: &Target, c: Cmd) -> bool {
    let changed = |hw: HWND| InvalidateRect(hw, null(), 0);
    match (t, c) {
        (Target::File { path, .. }, Cmd::Open) => {
            crate::fly::files::open_file(path);
            return true;
        }
        (Target::File { path, .. }, Cmd::Reveal) => {
            crate::fly::files::reveal_file(path);
            return true;
        }
        (Target::File { path, .. }, Cmd::CopyPath) => {
            crate::hist::set_text(hw, path);
        }
        (Target::File { path, .. }, Cmd::PinToggle) => start_toggle(path),
        (Target::File { path, .. }, Cmd::Properties) => {
            use windows_sys::Win32::UI::Shell::{SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW, ShellExecuteExW};
            let (verb, file) = (wide("properties"), wide(path));
            let mut info: SHELLEXECUTEINFOW = zeroed();
            info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
            info.fMask = SEE_MASK_INVOKEIDLIST;
            info.lpVerb = verb.as_ptr();
            info.lpFile = file.as_ptr();
            info.nShow = SW_SHOWNORMAL;
            ShellExecuteExW(&mut info);
            return true;
        }
        (Target::App { path, .. }, Cmd::Open) => {
            launch_path(path);
            return true;
        }
        (Target::App { path, .. }, Cmd::RunAs) => {
            ShellExecuteW(null_mut(), wide("runas").as_ptr(), wide(path).as_ptr(), null(), null(), SW_SHOWNORMAL);
            return true;
        }
        (Target::App { path, .. }, Cmd::Reveal) => {
            winrust_common::reveal(path);
            return true;
        }
        (Target::App { path, .. }, Cmd::PinToggle) => start_toggle(path),
        (Target::App { path, .. }, Cmd::Rename) => TILE_RENAME.set(Some((path.clone(), String::new()))),
        (Target::App { path, .. }, Cmd::Size(z)) => set_tile_size(path, z),
        (Target::App { path, .. }, Cmd::MoveTo(_) | Cmd::OutOfGroup | Cmd::PinTo(_)) => {
            let mut layout = PIN_LAYOUT.lock().unwrap();
            let moved = match c {
                Cmd::MoveTo(g) => locate(&layout, path).is_some_and(|from| {
                    let to = Dest::InGroup(g, group_len(&layout, g));
                    layout.move_app(from, to, default_group_name())
                }),
                Cmd::OutOfGroup => locate(&layout, path).is_some_and(|from| {
                    let to = Dest::Loose(layout.items.len());
                    layout.move_app(from, to, default_group_name())
                }),
                Cmd::PinTo(g) => {
                    layout.pin(path) && {
                        let (to, from) = (Dest::InGroup(g, group_len(&layout, g)), AppRef::Loose(layout.items.len() - 1));
                        layout.move_app(from, to, default_group_name())
                    }
                }
                _ => false,
            };
            if moved {
                save_pins(&layout);
            }
        }
        (Target::Group { name, .. }, Cmd::Fold) => toggle_fold(name),
        (_, Cmd::FoldAll) => fold_all(true),
        (_, Cmd::UnfoldAll) => fold_all(false),
        (Target::Group { item, name, .. }, Cmd::RenameGroup) => TILE_RENAME.set(Some((group_rename_key(*item, name), String::new()))),
        (Target::Group { name, .. }, Cmd::Color(col)) => set_group_color(name, col),
        (Target::Group { item, name, .. }, Cmd::CustomColor) => {
            let index = PIN_LAYOUT.lock().unwrap().items.iter().take(*item).filter(|it| matches!(it, StartItem::Group { .. })).count();
            let target = name.clone();
            crate::color_picker::open(hw, &tf!("Цвет «{}»", "Colour for “{}”", name), group_color(name, index), mix(card(), pal().text, 0.03), std::rc::Rc::new(move |c, _last| {
                set_group_color(&target, c); // written a moment after the last change
                repaint_start();
            }));
        }
        (_, Cmd::AllApps(v)) => {
            crate::set_opt(crate::Opt::StartAllPage, v);
            SCROLL_Y.set(0);
            SCROLL_LIST.set(0);
        }
        (_, Cmd::IconSize(v)) => {
            crate::set_opt(crate::Opt::StartIconSize, v);
            clear_icons(); // loaded again at the new size: sharp
        }
        (_, Cmd::StartSettings) => {
            crate::settings::start_settings(); // it closes Start itself
            return false;
        }
        _ => {}
    }
    changed(hw);
    false
}

// ---------- drawing ----------

/// The menu over Start's frame (after everything else, the RGB lights too).
pub(super) unsafe fn paint_start_menu(dc: HDC, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_semi: HFONT, f_text: Option<HFONT>) {
    MENU.with_borrow(|m| {
        let Some(m) = m.as_ref() else { return };
        let hang = m.sub.as_ref().map(|s| s.1);
        paint_panel(dc, m, &m.main, 0, hang, f_txt, f_small, f_glyph, f_semi, f_text);
        if let Some((_, _, p)) = &m.sub {
            paint_panel(dc, m, p, 1, None, f_txt, f_small, f_glyph, f_semi, f_text);
        }
    });
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_panel(dc: HDC, m: &Menu, p: &Panel, lvl: u8, hang: Option<usize>, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_semi: HFONT, f_text: Option<HFONT>) {
    let e = if animations_on() { ease_out(now_ms().saturating_sub(p.t0) as f32 / OPEN_MS) } else { 1.0 };
    let full = r(p.rect.left, p.rect.top, p.rect.right, p.rect.bottom);
    if e < 1.0 {
        damage(inset(full, -sc(SHADOW))); // unrolling: drawn again there alone, shadow and all
    }
    let light = style().light();
    let base = if light { mix(card(), 0xFF_FFFF, 0.6) } else { mix(card(), pal().text, 0.06) };
    let edge = mix(base, pal().text, if light { 0.18 } else { 0.14 });
    let hover = mix(base, pal().text, if light { 0.08 } else { 0.1 });
    // it unrolls from the pointer's side and slides the last few px into place
    let shown = ((full.bottom - full.top) as f32 * (0.4 + 0.6 * e)) as i32;
    let rc = if p.up { RECT { top: full.bottom - shown, ..full } } else { RECT { bottom: full.top + shown, ..full } };
    let dy = ((1.0 - e) * sc(8) as f32) as i32 * if p.up { 1 } else { -1 };
    let rad = sc(16);
    for (k, a) in [(sc(12), 0x0Cu32), (sc(7), 0x14), (sc(3), 0x1E)] {
        let alpha = ((a as f32) * e * if light { 0.7 } else { 1.0 }) as u32;
        fill_alpha(dc, RECT { left: rc.left - k + sc(2), top: rc.top - k + sc(5), right: rc.right + k - sc(2), bottom: rc.bottom + k + sc(7) }, alpha << 24, rad + 2 * k);
    }
    fill(dc, rc, edge, rad);
    fill(dc, inset(rc, 1), base, rad - 2);
    let saved = SaveDC(dc);
    IntersectClipRect(dc, rc.left + 1, rc.top + 1, rc.right - 1, rc.bottom - 1);
    let f_row = f_text.unwrap_or(f_txt);
    // the header: what the menu is for
    if p.head > 0 {
        let top = full.top + sc(PAD) + dy - sc(p.scroll);
        let (title, subtitle) = match &m.target {
            Target::App { path, name, pinned, store } => {
                let ic = cached_icon(&wide(path), start_icon_px());
                if !ic.is_null() {
                    draw_icon(dc, ic, full.left + sc(16), top + sc(11), sc(30));
                }
                let place = match m.facts.in_group.and_then(|g| m.facts.groups.iter().find(|x| x.0 == g)) {
                    Some((_, gname, _)) => tf!("В группе «{}»", "In “{}”", gname),
                    None if *pinned => t!("Закреплено в Пуске", "Pinned to Start", ja: "スタートにピン留め済み").to_string(),
                    None if *store => t!("Приложение из Store", "Store app", ja: "ストア アプリ").to_string(),
                    None => t!("Приложение", "App", ja: "アプリ").to_string(),
                };
                (name.clone(), place)
            }
            Target::Group { item, name, .. } => {
                let colour = m.facts.groups.iter().find(|g| g.0 == *item).and_then(|g| g.2).unwrap_or(pal().accent);
                let d = sc(14);
                fill(dc, RECT { left: full.left + sc(24) - d / 2, top: top + sc(26) - d / 2, right: full.left + sc(24) + d / 2, bottom: top + sc(26) + d / 2 }, colour, d);
                let n = PIN_LAYOUT.lock().unwrap().items.get(*item).map_or(0, |it| match it {
                    StartItem::Group { apps, .. } => apps.len(),
                    _ => 0,
                });
                (name.clone(), tf!("Группа · {} прил.", "Group · {} apps", n))
            }
            Target::File { path, name, dir } => {
                let ic = cached_icon(&wide(path), start_icon_px());
                if !ic.is_null() {
                    draw_icon(dc, ic, full.left + sc(16), top + sc(11), sc(30));
                }
                let folder = crate::fly::files::short_folder(path);
                (name.clone(), if *dir { tf!("Папка · {}", "Folder · {}", folder) } else { folder })
            }
            Target::Empty => (String::new(), String::new()),
        };
        SelectObject(dc, f_semi);
        text(dc, &title, RECT { left: full.left + sc(56), top: top + sc(8), right: full.right - sc(14), bottom: top + sc(28) }, pal().text, DT_LEFT);
        SelectObject(dc, f_small);
        text(dc, &subtitle, RECT { left: full.left + sc(56), top: top + sc(27), right: full.right - sc(14), bottom: top + sc(45) }, pal().dim, DT_LEFT);
        fill(dc, RECT { left: full.left + sc(12), top: top + sc(HEAD - 2), right: full.right - sc(12), bottom: top + sc(HEAD - 2) + sc(1).max(1) }, mix(base, pal().text, 0.1), 0);
    }
    let over = OVER.get();
    for (i, row) in p.rows.iter().enumerate() {
        let lr = p.row_rect(i);
        if lr.bottom <= p.rect.top || lr.top >= p.rect.bottom {
            continue;
        }
        let rr = RECT { top: sc(lr.top) + dy, bottom: sc(lr.bottom) + dy, ..r(lr.left, lr.top, lr.right, lr.bottom) };
        match &row.kind {
            RowKind::Sep => {
                let y = (rr.top + rr.bottom) / 2;
                fill(dc, RECT { left: rr.left + sc(6), top: y, right: rr.right - sc(6), bottom: y + sc(1).max(1) }, mix(base, pal().text, 0.1), 0);
            }
            RowKind::Swatches(cs) => {
                for (k, (c, cell)) in cs.iter().zip(swatch_cells(lr, cs.len())).enumerate() {
                    let cr = RECT { top: sc(cell.top) + dy, bottom: sc(cell.bottom) + dy, ..r(cell.left, cell.top, cell.right, cell.bottom) };
                    let hot = over == Some(Act::SMenu(lvl, i as u16, k as u8 + 1));
                    if row.dot == Some(*c) || hot {
                        let ring = if row.dot == Some(*c) { pal().accent } else { mix(base, pal().text, 0.45) };
                        fill(dc, inset(cr, -sc(3)), ring, sc(SWATCH) + sc(6));
                        fill(dc, inset(cr, -sc(1)), base, sc(SWATCH) + sc(2));
                    }
                    fill(dc, cr, *c, sc(SWATCH));
                }
            }
            RowKind::Cmd(_) | RowKind::Sub(_) => {
                // the row under the pointer, the keyboard's or the open submenu's: lit at once, as in Windows' own menus
                // (no fade: a fade of its own once shared its keys with the A-Z rows and never lit up)
                let on = row.enabled && (over.is_some_and(|a| matches!(a, Act::SMenu(l, j, _) if l == lvl && j as usize == i)) || p.sel == Some(i) || hang == Some(i));
                if on {
                    fill(dc, rr, hover, sc(10));
                }
                let fg = if row.enabled { pal().text } else { mix(pal().dim, base, 0.35) };
                let icon = RECT { left: rr.left + sc(8), right: rr.left + sc(34), ..rr };
                let (cx, cy) = ((icon.left + icon.right) / 2, (icon.top + icon.bottom) / 2);
                if let Some(d) = row.dot {
                    let c = if d == THEME_DOT { pal().accent } else { d };
                    let s = sc(12);
                    fill(dc, RECT { left: cx - s / 2, top: cy - s / 2, right: cx + s / 2, bottom: cy + s / 2 }, c, s);
                } else if let Some(z) = row.shape {
                    // the tile's shape, to scale: Small 1x1, Medium 2x2, Wide 4x2, Large 4x4 half-tile units
                    let (uw, uh) = z.units();
                    let u = sc(4);
                    let (w, h) = (uw as i32 * u + sc(2), uh as i32 * u + sc(2));
                    let b = RECT { left: cx - w / 2, top: cy - h / 2, right: cx - w / 2 + w, bottom: cy - h / 2 + h };
                    fill(dc, b, if row.checked { pal().accent } else { mix(base, pal().text, 0.5) }, sc(4));
                    fill(dc, inset(b, sc(1).max(1)), base, sc(3));
                } else if !row.glyph.is_empty() {
                    SelectObject(dc, f_glyph);
                    text(dc, row.glyph, icon, if row.enabled { mix(pal().dim, pal().text, 0.35) } else { fg }, DT_CENTER);
                }
                SelectObject(dc, f_row);
                text(dc, &row.label, RECT { left: rr.left + sc(42), right: rr.right - sc(34), ..rr }, fg, DT_LEFT);
                let tail = RECT { left: rr.right - sc(30), right: rr.right - sc(6), ..rr };
                SelectObject(dc, f_glyph);
                if matches!(row.kind, RowKind::Sub(_)) {
                    text(dc, "\u{E76C}", tail, pal().dim, DT_CENTER); // chevron right
                } else if row.checked {
                    text(dc, "\u{E73E}", tail, pal().accent, DT_CENTER); // check mark
                }
            }
        }
    }
    // a panel taller than Start: a thin bar shows where its rows are
    let max = p.max_scroll();
    if max > 0 {
        let (vis, all) = (p.rect.bottom - p.rect.top, content_h(p.head, &p.rows));
        let track = full.bottom - full.top - sc(16);
        let th = (track * vis / all.max(1)).max(sc(24));
        let ty = full.top + sc(8) + (track - th) * p.scroll / max;
        fill(dc, RECT { left: full.right - sc(5), top: ty, right: full.right - sc(2), bottom: ty + th }, mix(base, pal().text, 0.35), sc(3));
    }
    RestoreDC(dc, saved);
    SelectObject(dc, f_txt);
}

/// For the benchmark's pictures: the menu for `t` at `at`, with submenu `sub` open as the keyboard would open it.
pub(super) unsafe fn bench_menu(t: Target, at: (i32, i32), sub: Option<Sub>) {
    open_menu(null_mut(), t, at);
    MENU.with_borrow_mut(|m| {
        let Some(m) = m.as_mut() else { return };
        m.main.t0 = 0;
        if let Some(row) = sub.and_then(|s| m.main.rows.iter().position(|r| r.kind == RowKind::Sub(s))) {
            open_sub(m, row, true);
            if let Some((_, _, p)) = m.sub.as_mut() {
                p.t0 = 0;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts { groups: vec![(1, "Tools".into(), Some(0xFF0000)), (2, "Music".into(), None)], palette: vec![1, 2, 3], ..Facts::default() }
    }

    fn app(pinned: bool, store: bool) -> Target {
        Target::App { path: "C:\\a.exe".into(), name: "A".into(), pinned, store }
    }

    fn kinds(rows: &[Row]) -> Vec<RowKind> {
        rows.iter().map(|r| r.kind.clone()).collect()
    }

    #[test]
    fn an_app_menu_has_what_fits_the_app() {
        let pinned = kinds(&rows_for(&app(true, false), &facts()));
        assert!(pinned.contains(&RowKind::Sub(Sub::MoveTo)) && pinned.contains(&RowKind::Sub(Sub::Resize)) && pinned.contains(&RowKind::Cmd(Cmd::Rename)));
        assert!(pinned.contains(&RowKind::Cmd(Cmd::RunAs)) && pinned.contains(&RowKind::Cmd(Cmd::Reveal)));
        assert!(!pinned.contains(&RowKind::Sub(Sub::PinTo)));
        // not pinned: Pin to group, no Resize or Rename
        let loose = kinds(&rows_for(&app(false, false), &facts()));
        assert!(loose.contains(&RowKind::Sub(Sub::PinTo)) && !loose.contains(&RowKind::Sub(Sub::Resize)) && !loose.contains(&RowKind::Cmd(Cmd::Rename)));
        // a Store app has no file to run elevated or to show
        let store = kinds(&rows_for(&app(true, true), &facts()));
        assert!(!store.contains(&RowKind::Cmd(Cmd::RunAs)) && !store.contains(&RowKind::Cmd(Cmd::Reveal)));
        // with no groups, Pin to group is there but off
        let none = rows_for(&app(false, false), &Facts::default());
        assert!(none.iter().any(|r| r.kind == RowKind::Sub(Sub::PinTo) && !r.enabled));
    }

    #[test]
    fn move_to_marks_the_apps_own_group_and_offers_the_way_out() {
        let f = Facts { in_group: Some(2), ..facts() };
        let rows = sub_rows(Sub::MoveTo, &f);
        let music = rows.iter().find(|r| r.kind == RowKind::Cmd(Cmd::MoveTo(2))).unwrap();
        assert!(music.checked && !music.enabled, "its own group: checked, not pickable");
        let tools = rows.iter().find(|r| r.kind == RowKind::Cmd(Cmd::MoveTo(1))).unwrap();
        assert!(!tools.checked && tools.enabled && tools.dot == Some(0xFF0000));
        assert_eq!(music.dot, Some(THEME_DOT), "the theme's colour: the accent dot");
        assert!(rows.iter().any(|r| r.kind == RowKind::Cmd(Cmd::OutOfGroup)));
        // a loose app has no way out to offer
        assert!(!sub_rows(Sub::MoveTo, &facts()).iter().any(|r| r.kind == RowKind::Cmd(Cmd::OutOfGroup)));
        // the only group being its own: Move to group stays on for the way out
        let only = Facts { groups: vec![(1, "Tools".into(), None)], in_group: Some(1), ..Facts::default() };
        assert!(rows_for(&app(true, false), &only).iter().any(|r| r.kind == RowKind::Sub(Sub::MoveTo) && r.enabled));
    }

    #[test]
    fn checks_follow_the_choices() {
        let f = Facts { size: TileSize::Wide, all_page: 2, icon_size: 4, own: Some(2), ..facts() };
        let on = |rows: Vec<Row>| rows.into_iter().filter(|r| r.checked).map(|r| r.kind).collect::<Vec<_>>();
        assert_eq!(on(sub_rows(Sub::Resize, &f)), vec![RowKind::Cmd(Cmd::Size(TileSize::Wide))]);
        assert_eq!(on(sub_rows(Sub::AllApps, &f)), vec![RowKind::Cmd(Cmd::AllApps(2))]);
        assert_eq!(on(sub_rows(Sub::Icons, &f)), vec![RowKind::Cmd(Cmd::IconSize(4))]);
        let colour = sub_rows(Sub::Colour, &f);
        assert!(colour.iter().any(|r| r.kind == RowKind::Swatches(vec![1, 2, 3]) && r.dot == Some(2)));
        assert!(!colour.iter().any(|r| r.checked), "a palette colour: neither Theme nor Custom is checked");
    }

    #[test]
    fn menus_open_where_they_fit() {
        let b = RECT { left: 0, top: 0, right: 800, bottom: 600 };
        let at = |r: RECT| (r.left, r.top, r.right, r.bottom);
        // room right and below: at the pointer
        assert_eq!(at(place_menu((100, 100), (200, 300), b)), (100, 100, 300, 400));
        // near the right and bottom edges: flipped to the pointer's left and above it
        assert_eq!(at(place_menu((700, 500), (200, 300), b)), (500, 200, 700, 500));
        // too tall either way: against the bottom, cut to the room there is
        assert_eq!(at(place_menu((10, 300), (200, 900), b)), (10, 8, 210, 592));
        // a submenu: right of its parent, else left of it, else over it
        let parent = RECT { left: 100, top: 100, right: 380, bottom: 400 };
        assert_eq!(place_sub(parent, 150, (240, 200), b).left, 376);
        let right = RECT { left: 500, top: 100, right: 780, bottom: 400 };
        assert_eq!(place_sub(right, 150, (240, 200), b).left, 264);
        let narrow = RECT { left: 0, top: 0, right: 400, bottom: 600 };
        assert_eq!(place_sub(RECT { left: 100, top: 100, right: 380, bottom: 400 }, 150, (240, 200), narrow).right, 392);
        // near the bottom it moves up to fit
        assert_eq!(place_sub(parent, 550, (240, 200), b).bottom, 592);
    }

    #[test]
    fn the_keyboard_skips_what_cannot_be_picked() {
        let mut rows = rows_for(&app(true, false), &facts());
        rows[1].enabled = false; // Run as administrator, as if it were off
        assert_eq!(step(&rows, None, true), Some(0));
        assert_eq!(step(&rows, Some(0), true), Some(2), "over the one that is off");
        let sep = rows.iter().position(|r| r.kind == RowKind::Sep).unwrap();
        assert_eq!(step(&rows, Some(sep - 1), true), Some(sep + 1), "over the separator");
        assert_eq!(step(&rows, Some(0), false), Some(rows.len() - 1), "round the top");
        assert_eq!(step(&rows, None, false), Some(rows.len() - 1));
        assert_eq!(step(&[Row::sep()], None, true), None);
    }

    #[test]
    fn rows_stack_under_the_header() {
        let rows = vec![Row::cmd("", "a", Cmd::Open), Row::sep(), Row::cmd("", "b", Cmd::Open)];
        assert_eq!(row_top(HEAD, &rows, 0), PAD + HEAD);
        assert_eq!(row_top(HEAD, &rows, 2), PAD + HEAD + ROW + SEP);
        assert_eq!(content_h(0, &rows), 2 * PAD + 2 * ROW + SEP);
        let cells = swatch_cells(RECT { left: 10, top: 0, right: 300, bottom: SWATCH_ROW }, 3);
        assert_eq!(cells.len(), 3);
        assert_eq!(cells[1].left - cells[0].right, 6);
    }

    #[test]
    fn a_renamed_group_keeps_what_was_kept_by_its_name() {
        let mut m: HashMap<String, u32> = HashMap::from([("tools".to_string(), 5)]);
        assert!(rekey(&mut m, "Tools", "Utilities"));
        assert_eq!(m.get("utilities"), Some(&5));
        assert!(!m.contains_key("tools"));
        assert!(!rekey(&mut m, "Nothing", "X"));
    }

    #[test]
    fn apps_are_found_loose_or_in_a_group_and_group_renames_round_trip() {
        let layout = PinLayout::parse("C:\\a.exe\n[Tools]\n  C:\\t1.exe\n  C:\\t2.exe\n");
        assert_eq!(locate(&layout, "c:\\A.EXE"), Some(AppRef::Loose(0)));
        assert_eq!(locate(&layout, "C:\\t2.exe"), Some(AppRef::Member(1, 1)));
        assert_eq!(locate(&layout, "C:\\x.exe"), None);
        assert_eq!(group_len(&layout, 1), 2);
        let key = group_rename_key(1, "Tools");
        assert_eq!(group_rename_of(&key), Some((1, "Tools".to_string())));
        assert_eq!(group_rename_of("C:\\a.exe"), None, "an app's path is not a group's");
    }
}
