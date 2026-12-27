use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use jian_kit::prelude::*;
use jian_ui::prelude::*;

use openlark_core::model::{col_index_to_letters, Worksheet};
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::OpenLarkAppView;
use crate::caret_text::CaretTextLine;
use crate::icons;
use crate::theme::OpenLarkTheme;
use crate::views::sheet_extras;

const MIN_VISIBLE_COLS: usize = 14;
const MIN_VISIBLE_ROWS: usize = 26;
const ROW_HEADER_W: f32 = 44.0;
const COL_HEADER_H: f32 = 26.0;
const DATA_ROW_H: f32 = 28.0;

thread_local! {
    static SHEET_FONT_SIZE: Cell<u8> = const { Cell::new(11) };
    static SHEET_FROZEN_HEADER: Cell<bool> = const { Cell::new(true) };
    static SHEET_FILTER_ENABLED: Cell<bool> = const { Cell::new(false) };
    static SHEET_UNDERLINED_CELLS: RefCell<HashSet<(usize, usize, usize)>> =
        RefCell::new(HashSet::new());
}

fn current_sheet_font_pt() -> u8 {
    SHEET_FONT_SIZE.with(Cell::get)
}

fn cycle_sheet_font_pt() {
    SHEET_FONT_SIZE.with(|c| {
        let next = match c.get() {
            11 => 12,
            12 => 14,
            _ => 11,
        };
        c.set(next);
    });
}

fn is_header_frozen() -> bool {
    SHEET_FROZEN_HEADER.with(Cell::get)
}

fn toggle_header_frozen() {
    SHEET_FROZEN_HEADER.with(|c| c.set(!c.get()));
}

fn is_filter_enabled() -> bool {
    SHEET_FILTER_ENABLED.with(Cell::get)
}

fn toggle_filter_enabled() {
    SHEET_FILTER_ENABLED.with(|c| c.set(!c.get()));
}

fn is_cell_underlined(tab_idx: usize, r: usize, c: usize) -> bool {
    SHEET_UNDERLINED_CELLS.with(|set| set.borrow().contains(&(tab_idx, r, c)))
}

fn toggle_cell_underlined(tab_idx: usize, r: usize, c: usize) {
    SHEET_UNDERLINED_CELLS.with(|set| {
        let mut s = set.borrow_mut();
        if !s.remove(&(tab_idx, r, c)) {
            s.insert((tab_idx, r, c));
        }
    });
}

fn apply_formula_bar_with_undo(
    this: &mut OpenLarkAppView,
    raw: &str,
    tcx: &mut Context<OpenLarkAppView>,
) {
    let tab_idx = this.active_sheet_tab_idx;
    let (r, c) = this.selected_cell;
    let doc_id = this.active_sheet_doc_id;
    let old_raw = this
        .snapshot
        .sheets
        .iter()
        .find(|s| s.doc_id == doc_id)
        .or_else(|| this.snapshot.sheets.first())
        .and_then(|wb| wb.sheets.get(tab_idx))
        .and_then(|ws| ws.get_cell(r, c))
        .map(|cell| cell.raw.clone())
        .unwrap_or_default();
    if old_raw != raw {
        this.push_sheet_undo(r, c, old_raw.clone(), raw.to_string());
        this.record_sheet_cell_history(tab_idx, r, c, old_raw, raw.to_string());
    }
    this.sheet_editing_cell = None;
    this.apply_sheet_formula(raw, tcx);
}

#[derive(Debug, Clone, Copy)]
struct SheetStats {
    numeric_count: usize,
    sum: f64,
    avg: f64,
}

fn parse_numeric(s: &str) -> Option<f64> {
    let cleaned = s
        .trim()
        .trim_start_matches('¥')
        .trim_end_matches('%')
        .replace(',', "");
    if cleaned.is_empty() {
        return None;
    }
    cleaned.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn compute_sheet_stats(ws: &Worksheet) -> SheetStats {
    let mut numeric_count = 0usize;
    let mut sum = 0.0f64;
    for cell in &ws.cells {
        if let Some(v) = parse_numeric(&cell.computed) {
            numeric_count += 1;
            sum += v;
        }
    }
    let avg = if numeric_count > 0 {
        sum / numeric_count as f64
    } else {
        0.0
    };
    SheetStats {
        numeric_count,
        sum,
        avg,
    }
}

fn format_int_commas(n: i64) -> String {
    let neg = n < 0;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + usize::from(neg));
    if neg {
        out.push('-');
    }
    let len = digits.len();
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn format_stat_number(v: f64) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    if (v - v.round()).abs() < 1e-6 {
        format_int_commas(v.round() as i64)
    } else {
        let rounded = (v * 100.0).round() / 100.0;
        let whole = rounded.trunc() as i64;
        let frac = format!("{:.2}", rounded.abs().fract());
        let frac_part = frac
            .strip_prefix("0.")
            .unwrap_or("00")
            .trim_end_matches('0');
        if frac_part.is_empty() {
            format_int_commas(whole)
        } else {
            format!("{}.{frac_part}", format_int_commas(whole))
        }
    }
}

fn format_cell_display(display: &str, num_fmt: Option<&str>) -> String {
    let Some(fmt) = num_fmt else {
        return display.to_string();
    };
    let Some(val) = parse_numeric(display) else {
        return display.to_string();
    };
    match fmt {
        "currency" => format!("¥{}", format_stat_number(val)),
        "percent" => format!("{:.1}%", val * 100.0),
        "decimal" => format!("{val:.2}"),
        _ => display.to_string(),
    }
}

fn is_cell_bold(view: &OpenLarkAppView, tab_idx: usize, r: usize, c: usize) -> bool {
    let toggled = view.sheet_cell_bold.contains(&(tab_idx, r, c));
    if r == 0 {
        !toggled
    } else {
        toggled
    }
}

fn col_width(col: usize, mode: LayoutMode) -> f32 {
    match mode {
        LayoutMode::Compact => match col {
            0 => 112.0,
            _ => 76.0,
        },
        LayoutMode::Medium => match col {
            0 => 136.0,
            1..=4 => 90.0,
            _ => 84.0,
        },
        LayoutMode::Expanded => match col {
            0 => 156.0,
            1 => 92.0,
            2 => 94.0,
            3 => 98.0,
            4 => 88.0,
            _ => 86.0,
        },
    }
}

fn hairline_h(color: Color) -> Div {
    div().w_full().h(1.0).flex_shrink_0().bg(color)
}

fn toolbar_sep(color: Color) -> Div {
    div().w(1.0).h(16.0).mx(4.0).flex_shrink_0().bg(color)
}

#[allow(clippy::too_many_arguments)]
fn toolbar_action_btn(
    id: impl Into<ElementId>,
    label: &'static str,
    active: bool,
    disabled: bool,
    italic: bool,
    bold: bool,
    underline: bool,
    min_w_px: f32,
    theme: OpenLarkTheme,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    let hover_bg = theme.hover_bg;
    let active_bg = theme.active_bg;
    let fg = if active {
        theme.kit.accent
    } else if disabled {
        theme.kit.text_muted
    } else {
        theme.kit.text_primary
    };

    let inner = if underline {
        v_flex()
            .items_center()
            .justify_center()
            .gap(1.0)
            .child(
                text(label)
                    .size(12.0)
                    .weight(if bold { 700 } else { 500 })
                    .color(fg),
            )
            .child(div().w(10.0).h(1.0).bg(fg))
    } else {
        h_flex().items_center().justify_center().child(
            text(label)
                .size(12.0)
                .weight(if bold { 700 } else { 500 })
                .italic(italic)
                .color(fg),
        )
    };

    let mut btn = h_flex()
        .id(id)
        .min_w(min_w_px)
        .h(26.0)
        .px(6.0)
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(4.0)
        .cursor(if disabled {
            CursorStyle::NotAllowed
        } else {
            CursorStyle::Pointer
        })
        .when(active, |d| d.bg(active_bg))
        .when(disabled, |d| d.opacity(0.5))
        .child(inner);

    if !disabled {
        btn = btn
            .hover(move |s| s.bg(if active { active_bg } else { hover_bg }))
            .on_click(move |_, win, app| on_click(win, app));
    }
    btn
}

#[allow(clippy::too_many_arguments)]
fn render_toolbar(
    view: &OpenLarkAppView,
    tab_idx: usize,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    sel_r: usize,
    sel_c: usize,
    stats: SheetStats,
) -> Div {
    let is_compact = profile.mode == LayoutMode::Compact;
    let is_expanded = profile.mode == LayoutMode::Expanded;
    let hover_bg = theme.hover_bg;
    let active_bg = theme.active_bg;
    let grid_line = theme.kit.border;
    let muted = theme.kit.text_muted;
    let secondary = theme.kit.text_secondary;
    let primary = theme.kit.text_primary;
    let accent = theme.kit.accent;

    let sel_key = (tab_idx, sel_r, sel_c);
    let sel_bold = is_cell_bold(view, tab_idx, sel_r, sel_c);
    let sel_italic = view.sheet_cell_italic.contains(&sel_key);
    let sel_underline = is_cell_underlined(tab_idx, sel_r, sel_c);
    let sel_align = view.sheet_cell_align.get(&sel_key).copied();
    let sel_num_fmt = view.sheet_cell_num_fmt.get(&sel_key).map(|s| s.as_str());
    let can_undo = view.can_undo_active();
    let can_redo = view.can_redo_active();
    let font_pt = current_sheet_font_pt();
    let header_frozen = is_header_frozen();
    let filter_on = is_filter_enabled();

    let align_label = match sel_align {
        Some(0) => "左对齐",
        Some(1) => "居中",
        Some(2) => "右对齐",
        _ => "对齐",
    };

    let e_undo = entity.clone();
    let e_redo = entity.clone();
    let e_size = entity.clone();
    let e_bold = entity.clone();
    let e_italic = entity.clone();
    let e_under = entity.clone();
    let e_align = entity.clone();
    let e_yen = entity.clone();
    let e_pct = entity.clone();
    let e_dec = entity.clone();
    let e_freeze = entity.clone();
    let e_filter = entity.clone();
    let e_search = entity.clone();
    let e_ai = entity.clone();

    let sum_str = format_stat_number(stats.sum);

    let mut left_tools = h_flex()
        .flex_1()
        .h_full()
        .items_center()
        .gap(2.0)
        .overflow_hidden()
        .child(toolbar_action_btn(
            "sheet-tb-undo",
            "撤销",
            false,
            !can_undo,
            false,
            false,
            false,
            36.0,
            theme,
            move |win, app| {
                e_undo.update(app, |this, tcx| {
                    this.undo_active_module(tcx);
                    win.focus(&this.sheet_grid_focus);
                    tcx.notify();
                });
            },
        ))
        .child(toolbar_action_btn(
            "sheet-tb-redo",
            "重做",
            false,
            !can_redo,
            false,
            false,
            false,
            36.0,
            theme,
            move |win, app| {
                e_redo.update(app, |this, tcx| {
                    this.redo_active_module(tcx);
                    win.focus(&this.sheet_grid_focus);
                    tcx.notify();
                });
            },
        ))
        .child(toolbar_sep(grid_line))
        .child(
            h_flex()
                .id("sheet-tb-fontsize")
                .h(26.0)
                .px(7.0)
                .gap(4.0)
                .flex_shrink_0()
                .items_center()
                .rounded(4.0)
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, win, app| {
                    cycle_sheet_font_pt();
                    e_size.update(app, |this, tcx| {
                        win.focus(&this.sheet_grid_focus);
                        tcx.notify();
                    });
                })
                .child(text(format!("字号 {font_pt}")).size(12.0).color(primary))
                .child(icons::chevron_down(11.0, muted)),
        )
        .child(toolbar_sep(grid_line))
        .child(toolbar_action_btn(
            "sheet-tb-bold",
            "B",
            sel_bold,
            false,
            false,
            true,
            false,
            26.0,
            theme,
            move |win, app| {
                e_bold.update(app, |this, tcx| {
                    this.toggle_sheet_bold();
                    win.focus(&this.sheet_grid_focus);
                    tcx.notify();
                });
            },
        ))
        .child(toolbar_action_btn(
            "sheet-tb-italic",
            "I",
            sel_italic,
            false,
            true,
            false,
            false,
            26.0,
            theme,
            move |win, app| {
                e_italic.update(app, |this, tcx| {
                    this.toggle_sheet_italic();
                    win.focus(&this.sheet_grid_focus);
                    tcx.notify();
                });
            },
        ))
        .child(toolbar_action_btn(
            "sheet-tb-underline",
            "U",
            sel_underline,
            false,
            false,
            false,
            true,
            26.0,
            theme,
            move |win, app| {
                e_under.update(app, |this, tcx| {
                    let (r, c) = this.selected_cell;
                    toggle_cell_underlined(this.active_sheet_tab_idx, r, c);
                    win.focus(&this.sheet_grid_focus);
                    tcx.notify();
                });
            },
        ))
        .child(toolbar_sep(grid_line))
        .child(
            h_flex()
                .id("sheet-tb-align")
                .h(26.0)
                .px(7.0)
                .gap(4.0)
                .flex_shrink_0()
                .items_center()
                .rounded(4.0)
                .when(sel_align.is_some(), |d| d.bg(active_bg))
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(if sel_align.is_some() {
                        active_bg
                    } else {
                        hover_bg
                    })
                })
                .on_click(move |_, win, app| {
                    e_align.update(app, |this, tcx| {
                        this.cycle_sheet_align();
                        win.focus(&this.sheet_grid_focus);
                        tcx.notify();
                    });
                })
                .child(icons::outline(
                    13.0,
                    if sel_align.is_some() { accent } else { secondary },
                ))
                .when(!is_compact, |d| {
                    d.child(
                        text(align_label)
                            .size(12.0)
                            .weight(if sel_align.is_some() { 500 } else { 400 })
                            .color(if sel_align.is_some() { accent } else { primary }),
                    )
                })
                .child(icons::chevron_down(
                    10.0,
                    if sel_align.is_some() { accent } else { muted },
                )),
        )
        .child(toolbar_sep(grid_line))
        .child(toolbar_action_btn(
            "sheet-tb-fmt-yen",
            "¥",
            sel_num_fmt == Some("currency"),
            false,
            false,
            true,
            false,
            26.0,
            theme,
            move |win, app| {
                e_yen.update(app, |this, tcx| {
                    this.set_sheet_num_fmt("currency");
                    win.focus(&this.sheet_grid_focus);
                    tcx.notify();
                });
            },
        ))
        .child(toolbar_action_btn(
            "sheet-tb-fmt-pct",
            "%",
            sel_num_fmt == Some("percent"),
            false,
            false,
            true,
            false,
            26.0,
            theme,
            move |win, app| {
                e_pct.update(app, |this, tcx| {
                    this.set_sheet_num_fmt("percent");
                    win.focus(&this.sheet_grid_focus);
                    tcx.notify();
                });
            },
        ))
        .child(toolbar_action_btn(
            "sheet-tb-fmt-dec",
            ".00",
            sel_num_fmt == Some("decimal"),
            false,
            false,
            false,
            false,
            28.0,
            theme,
            move |win, app| {
                e_dec.update(app, |this, tcx| {
                    this.set_sheet_num_fmt("decimal");
                    win.focus(&this.sheet_grid_focus);
                    tcx.notify();
                });
            },
        ));

    if !is_compact {
        left_tools = left_tools
            .child(toolbar_sep(grid_line))
            .child(
                h_flex()
                    .id("sheet-tb-freeze")
                    .h(26.0)
                    .px(7.0)
                    .gap(4.0)
                    .flex_shrink_0()
                    .items_center()
                    .rounded(4.0)
                    .when(header_frozen, |d| d.bg(active_bg))
                    .cursor_pointer()
                    .hover(move |s| {
                        s.bg(if header_frozen { active_bg } else { hover_bg })
                    })
                    .on_click(move |_, win, app| {
                        toggle_header_frozen();
                        e_freeze.update(app, |this, tcx| {
                            win.focus(&this.sheet_grid_focus);
                            tcx.notify();
                        });
                    })
                    .child(icons::grid_view(
                        13.0,
                        if header_frozen { accent } else { secondary },
                    ))
                    .child(
                        text("冻结")
                            .size(12.0)
                            .weight(if header_frozen { 500 } else { 400 })
                            .color(if header_frozen { accent } else { primary }),
                    ),
            )
            .child(
                h_flex()
                    .id("sheet-tb-filter")
                    .h(26.0)
                    .px(7.0)
                    .gap(4.0)
                    .flex_shrink_0()
                    .items_center()
                    .rounded(4.0)
                    .when(filter_on, |d| d.bg(active_bg))
                    .cursor_pointer()
                    .hover(move |s| {
                        s.bg(if filter_on { active_bg } else { hover_bg })
                    })
                    .on_click(move |_, win, app| {
                        toggle_filter_enabled();
                        e_filter.update(app, |this, tcx| {
                            win.focus(&this.sheet_grid_focus);
                            tcx.notify();
                        });
                    })
                    .child(icons::list_view(
                        13.0,
                        if filter_on { accent } else { secondary },
                    ))
                    .child(
                        text("筛选")
                            .size(12.0)
                            .weight(if filter_on { 500 } else { 400 })
                            .color(if filter_on { accent } else { primary }),
                    ),
            );
    }

    if is_expanded {
        left_tools = left_tools
            .child(
                h_flex()
                    .id("sheet-tb-search")
                    .h(26.0)
                    .px(7.0)
                    .gap(4.0)
                    .flex_shrink_0()
                    .items_center()
                    .rounded(4.0)
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .on_click(move |_, _, app| {
                        e_search.update(app, |this, tcx| {
                            this.search_open = true;
                            tcx.notify();
                        });
                    })
                    .child(icons::search(13.0, secondary))
                    .child(text("查找").size(12.0).color(primary)),
            )
            .child(toolbar_sep(grid_line))
            .child(
                h_flex()
                    .id("sheet-tb-ai")
                    .h(26.0)
                    .px(7.0)
                    .gap(4.0)
                    .flex_shrink_0()
                    .items_center()
                    .rounded(4.0)
                    .cursor_pointer()
                    .hover(move |s| s.bg(active_bg))
                    .on_click(move |_, _, app| {
                        e_ai.update(app, |this, tcx| {
                            this.ai_drawer_open = !this.ai_drawer_open;
                            tcx.notify();
                        });
                    })
                    .child(icons::sparkles(13.0, accent))
                    .child(text("AI 分析").size(12.0).weight(500).color(accent)),
            );
    }

    let mut bar = h_flex()
        .id("sheet-format-toolbar")
        .w_full()
        .h(38.0)
        .px(10.0)
        .gap(8.0)
        .flex_shrink_0()
        .items_center()
        .justify_between()
        .bg(theme.canvas_bg)
        .overflow_hidden()
        .child(left_tools);

    if !is_compact {
        bar = bar.child(
            h_flex()
                .id("sheet-tb-summary")
                .h(24.0)
                .px(8.0)
                .gap(8.0)
                .flex_shrink_0()
                .items_center()
                .rounded(4.0)
                .bg(theme.sidebar_bg)
                .child(
                    h_flex()
                        .gap(3.0)
                        .items_center()
                        .child(text("计数").size(11.0).color(muted))
                        .child(
                            text(stats.numeric_count.to_string())
                                .size(11.5)
                                .weight(600)
                                .color(primary),
                        ),
                )
                .child(div().w(1.0).h(10.0).bg(grid_line))
                .child(
                    h_flex()
                        .gap(3.0)
                        .items_center()
                        .child(text("求和").size(11.0).color(muted))
                        .child(text(sum_str).size(11.5).weight(600).color(accent)),
                ),
        );
    }

    bar
}

fn render_formula_bar(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    sel_a1: String,
    sel_computed: String,
    sel_is_formula: bool,
) -> Div {
    let grid_line = theme.kit.border;
    let hover_bg = theme.hover_bg;
    let accent_hover = theme.kit.accent_hover;

    let formula_state = view.formula_input.clone();
    let formula_state_enter = view.formula_input.clone();
    let formula_state_fx = view.formula_input.clone();
    let e_enter = entity.clone();
    let e_apply = entity.clone();

    let mut formula_input_theme = theme.kit;
    formula_input_theme.density = Density::Compact;
    formula_input_theme.surface = theme.canvas_bg;
    formula_input_theme.border = theme.canvas_bg;
    formula_input_theme.radius_md = 0.0;
    formula_input_theme.focus_ring = theme.canvas_bg;
    formula_input_theme.focus_ring_width = 0.0;

    h_flex()
        .id("sheet-formula-bar")
        .w_full()
        .h(32.0)
        .flex_shrink_0()
        .items_center()
        .bg(theme.canvas_bg)
        .overflow_hidden()
        .child(
            h_flex()
                .id("sheet-name-box")
                .w(72.0)
                .h_full()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .child(
                    text(sel_a1)
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                ),
        )
        .child(div().w(1.0).h_full().flex_shrink_0().bg(grid_line))
        .child(
            h_flex()
                .id("sheet-fx-btn")
                .w(34.0)
                .h_full()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, win, app| {
                    let fh = formula_state_fx.update(app, |inp, icx| {
                        if !inp.value().trim_start().starts_with('=') {
                            inp.set_value("=SUM()");
                        }
                        icx.notify();
                        inp.focus_handle().clone()
                    });
                    win.focus(&fh);
                })
                .child(
                    text("fx")
                        .size(12.5)
                        .weight(600)
                        .italic(true)
                        .color(theme.kit.text_muted),
                ),
        )
        .child(div().w(1.0).h(16.0).flex_shrink_0().bg(grid_line))
        .child(
            h_flex()
                .flex_1()
                .h_full()
                .items_center()
                .overflow_hidden()
                .cursor(CursorStyle::Text)
                .on_key_down(move |ev, win, app| {
                    if ev.keystroke.key == "enter" {
                        let raw = formula_state_enter.read(app).value().to_string();
                        e_enter.update(app, |this, tcx| {
                            apply_formula_bar_with_undo(this, &raw, tcx);
                            win.focus(&this.sheet_grid_focus);
                            tcx.notify();
                        });
                        true
                    } else if ev.keystroke.key == "tab" {
                        let raw = formula_state_enter.read(app).value().to_string();
                        let matches = sheet_extras::match_formula_autocomplete(&raw, 7);
                        if !matches.is_empty() {
                            let chosen = matches[0].name;
                            let next_val = sheet_extras::apply_formula_autocomplete(&raw, chosen);
                            formula_state_enter.update(app, |inp, icx| {
                                inp.set_value(next_val);
                                icx.notify();
                            });
                            e_enter.update(app, |this, tcx| {
                                this.sheet_extras.autocomplete_idx = 0;
                                tcx.notify();
                            });
                            true
                        } else {
                            false
                        }
                    } else if ev.keystroke.key == "escape" {
                        e_enter.update(app, |this, tcx| {
                            let (r, c) = this.selected_cell;
                            this.sheet_editing_cell = None;
                            this.sheet_extras.autocomplete_dismissed = true;
                            this.select_sheet_cell(r, c, false, Some(win), tcx);
                            tcx.notify();
                        });
                        true
                    } else {
                        false
                    }
                })
                .child(Input::new("formula-input", formula_state.clone()).theme(formula_input_theme)),
        )
        .child(
            h_flex()
                .pl(4.0)
                .pr(8.0)
                .gap(8.0)
                .h_full()
                .flex_shrink_0()
                .items_center()
                .child(crate::workbench::references::shortcuts::from_sheet(view,theme,entity))
                .when(sel_is_formula && !sel_computed.is_empty(), |d| {
                    let is_err = sel_computed.starts_with('#');
                    d.child(
                        text(format!("= {sel_computed}"))
                            .size(11.5)
                            .weight(if is_err { 600 } else { 400 })
                            .color(if is_err {
                                theme.kit.destructive
                            } else {
                                theme.kit.text_muted
                            }),
                    )
                })
                .child(
                    h_flex()
                        .id("formula-apply-btn")
                        .h(22.0)
                        .px(9.0)
                        .gap(4.0)
                        .items_center()
                        .justify_center()
                        .rounded(4.0)
                        .bg(theme.kit.accent)
                        .cursor_pointer()
                        .hover(move |s| s.bg(accent_hover))
                        .on_click(move |_, win, app| {
                            let raw = formula_state.read(app).value().to_string();
                            e_apply.update(app, |this, tcx| {
                                apply_formula_bar_with_undo(this, &raw, tcx);
                                win.focus(&this.sheet_grid_focus);
                                tcx.notify();
                            });
                        })
                        .child(icons::check(11.0, Color::WHITE))
                        .child(text("应用").size(11.5).weight(600).color(Color::WHITE)),
                ),
        )
}

fn render_grid(
    view: &OpenLarkAppView,
    ws: &Worksheet,
    tab_idx: usize,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let is_dark = matches!(
        theme.kit.mode,
        ThemeMode::Dark | ThemeMode::HighContrastDark
    );
    let grid_line = theme.kit.border;
    let header_bg = theme.sidebar_bg;
    let active_hdr_bg = if is_dark {
        theme.active_bg
    } else {
        Color::rgb_u8(232, 240, 254) // #E8F0FE
    };
    let sel_cell_bg = if is_dark {
        theme.callout_bg
    } else {
        Color::rgb_u8(238, 244, 255) // #EEF4FF
    };
    let edit_cell_bg = if is_dark {
        theme.canvas_bg
    } else {
        Color::WHITE
    };
    let header_row_tint = if is_dark {
        Color::rgb_u8(30, 33, 38)
    } else {
        Color::rgb_u8(247, 248, 250) // #F7F8FA
    };

    let (sel_r, sel_c) = view.selected_cell;
    let total_cols = ws.cols.max(MIN_VISIBLE_COLS);
    let total_rows = ws.rows.max(MIN_VISIBLE_ROWS);
    let cell_font_px = match current_sheet_font_pt() {
        12 => 13.0,
        14 => 14.5,
        _ => 12.0,
    };
    let header_frozen = is_header_frozen();
    let filter_on = is_filter_enabled();
    let error_cell_bg = if is_dark {
        Color::rgba_u8(245, 74, 69, 0.14)
    } else {
        Color::rgb_u8(255, 241, 240)
    };

    // Sticky-look column header row with 1px crisp gridlines via bg(grid_line) + gap_x(1.0)
    let e_corner = entity.clone();

    let mut col_header_row = h_flex()
        .id("sheet-col-header-row")
        .w_full()
        .h(COL_HEADER_H)
        .flex_shrink_0()
        .bg(grid_line)
        .gap_x(1.0)
        .child(
            h_flex()
                .id("sheet-corner-cell")
                .w(ROW_HEADER_W)
                .h_full()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .bg(header_bg)
                .cursor_pointer()
                .on_click(move |_, win, app| {
                    e_corner.update(app, |this, tcx| {
                        this.select_sheet_cell(0, 0, false, Some(win), tcx);
                        tcx.notify();
                    });
                })
                .child(div().w(8.0).h(8.0).rounded(1.0).bg(grid_line)),
        );

    let visible_cols: Vec<usize> = (0..total_cols)
        .filter(|&c| {
            !view
                .sheet_extras
                .col_groups
                .iter()
                .any(|g| g.collapsed && c > g.start && c <= g.end)
        })
        .collect();
    let visible_rows = sheet_extras::compute_visible_rows(ws, total_rows, &view.sheet_extras);
    let remote_selections = view.active_sheet_remote_selections();

    for &c in &visible_cols {
        let cw = col_width(c, profile.mode);
        let is_active_col = c == sel_c;
        let e_chdr = entity.clone();
        let col_group_state = view
            .sheet_extras
            .col_groups
            .iter()
            .find(|g| g.start == c)
            .map(|g| (g.start, g.end, g.collapsed));
        let e_cgrp = entity.clone();
        let e_cflt = entity.clone();
        let has_col_filter = view
            .sheet_extras
            .hidden_values_by_col
            .get(&c)
            .is_some_and(|s| !s.is_empty())
            || view.sheet_extras.sort_by_col.is_some_and(|(sc, _)| sc == c);

        let mut hdr = h_flex()
            .id(("sheet-col-hdr", c))
            .relative()
            .w(cw)
            .h_full()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .gap(4.0)
            .bg(if is_active_col {
                active_hdr_bg
            } else {
                header_bg
            })
            .cursor_pointer()
            .on_click(move |_, win, app| {
                e_chdr.update(app, |this, tcx| {
                    let r = this.selected_cell.0;
                    this.select_sheet_cell(r, c, false, Some(win), tcx);
                    tcx.notify();
                });
            });

        if let Some((gs, ge, collapsed)) = col_group_state {
            hdr = hdr.child(
                div()
                    .id(("sheet-col-grp-tog", c))
                    .px(3.0)
                    .rounded(2.0)
                    .bg(theme.active_bg)
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        e_cgrp.update(app, |this, tcx| {
                            this.add_or_toggle_col_group(gs, ge);
                            tcx.notify();
                        });
                    })
                    .child(
                        text(if collapsed { "+" } else { "-" })
                            .size(10.0)
                            .weight(700)
                            .color(theme.kit.accent),
                    ),
            );
        }

        hdr = hdr
            .child(
                text(col_index_to_letters(c))
                    .size(11.5)
                    .weight(if is_active_col { 700 } else { 500 })
                    .color(if is_active_col {
                        theme.kit.accent
                    } else {
                        theme.kit.text_secondary
                    }),
            )
            .child(
                div()
                    .id(("sheet-col-flt-btn", c))
                    .px(2.0)
                    .rounded(2.0)
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        e_cflt.update(app, |this, tcx| {
                            this.sheet_extras.filter_popup_col =
                                if this.sheet_extras.filter_popup_col == Some(c) {
                                    None
                                } else {
                                    Some(c)
                                };
                            tcx.notify();
                        });
                    })
                    .child(icons::chevron_down(
                        9.5,
                        if has_col_filter {
                            theme.kit.accent
                        } else {
                            theme.kit.text_muted
                        },
                    )),
            )
            .when(is_active_col, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(0.0)
                        .right(0.0)
                        .bottom(0.0)
                        .h(2.0)
                        .bg(theme.kit.accent),
                )
            });

        col_header_row = col_header_row.child(hdr);
    }

    let mut rows_col = v_flex()
        .id("sheet-grid-rows")
        .w_full()
        .bg(grid_line)
        .gap_y(1.0)
        .pb(1.0)
        .child(col_header_row);

    for r in visible_rows {
        let is_active_row = r == sel_r;
        let e_rhdr = entity.clone();
        let row_group_state = view
            .sheet_extras
            .row_groups
            .iter()
            .find(|g| g.start == r)
            .map(|g| (g.start, g.end, g.collapsed));
        let e_rgrp = entity.clone();

        let mut row_hdr = h_flex()
            .id(("sheet-row-hdr", r))
            .relative()
            .w(ROW_HEADER_W)
            .h_full()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .gap(2.0)
            .bg(if is_active_row {
                active_hdr_bg
            } else {
                header_bg
            })
            .cursor_pointer()
            .on_click(move |_, win, app| {
                e_rhdr.update(app, |this, tcx| {
                    let c = this.selected_cell.1;
                    this.select_sheet_cell(r, c, false, Some(win), tcx);
                    tcx.notify();
                });
            });

        if let Some((gs, ge, collapsed)) = row_group_state {
            row_hdr = row_hdr.child(
                div()
                    .id(("sheet-row-grp-tog", r))
                    .px(2.0)
                    .rounded(2.0)
                    .bg(theme.active_bg)
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        e_rgrp.update(app, |this, tcx| {
                            this.add_or_toggle_row_group(gs, ge);
                            tcx.notify();
                        });
                    })
                    .child(
                        text(if collapsed { "+" } else { "-" })
                            .size(9.5)
                            .weight(700)
                            .color(theme.kit.accent),
                    ),
            );
        }

        row_hdr = row_hdr
            .child(
                text(format!("{}", r + 1))
                    .size(11.0)
                    .weight(if is_active_row { 700 } else { 400 })
                    .color(if is_active_row {
                        theme.kit.accent
                    } else {
                        theme.kit.text_muted
                    }),
            )
            .when(is_active_row, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(0.0)
                        .bottom(0.0)
                        .right(0.0)
                        .w(2.0)
                        .bg(theme.kit.accent),
                )
            });

        let mut row_el = h_flex()
            .id(("sheet-row", r))
            .w_full()
            .h(DATA_ROW_H)
            .flex_shrink_0()
            .bg(grid_line)
            .gap_x(1.0)
            .child(row_hdr);

        for &c in &visible_cols {
            // Merged-cell span handling: skip covered non-anchor cells; widen anchor cell
            let merge_region = view
                .sheet_extras
                .merged_regions
                .iter()
                .copied()
                .find(|m| m.contains(tab_idx, r, c));
            if let Some(m) = merge_region {
                if !m.is_anchor(tab_idx, r, c) {
                    continue;
                }
            }
            let cw = if let Some(m) = merge_region {
                let mut total_w = 0.0_f32;
                let mut span_cnt = 0usize;
                for mc in m.c1..=m.c2 {
                    if visible_cols.contains(&mc) {
                        total_w += col_width(mc, profile.mode);
                        span_cnt += 1;
                    }
                }
                total_w + span_cnt.saturating_sub(1) as f32
            } else {
                col_width(c, profile.mode)
            };

            let is_sel = (r, c) == (sel_r, sel_c);
            let is_editing = view.sheet_editing_cell == Some((r, c));
            let cell = ws.get_cell(r, c);
            let cell_key = (tab_idx, r, c);
            let raw_display = cell.map(|x|
                openlark_core::formats::display_value(&view.snapshot, view.active_sheet_doc_id, x)
            ).unwrap_or("");
            let is_formula = cell.is_some_and(|x| x.raw.starts_with('='));
            let is_error = raw_display.starts_with('#');
            let is_numeric =
                !is_error && !raw_display.is_empty() && parse_numeric(raw_display).is_some();
            let is_data_header = r == 0 && cell.is_some();

            let cond_eval = sheet_extras::evaluate_cell_cond_visual(
                ws,
                &view.sheet_extras,
                tab_idx,
                r,
                c,
            );
            let sparkline = sheet_extras::resolve_cell_sparkline(
                ws,
                &view.sheet_extras,
                tab_idx,
                r,
                c,
            );
            let remote_sel = remote_selections
                .iter()
                .find(|s| s.row == r && s.col == c);

            let cell_bold = is_cell_bold(view, tab_idx, r, c);
            let cell_italic = view.sheet_cell_italic.contains(&cell_key);
            let cell_underline = is_cell_underlined(tab_idx, r, c);
            let cell_align = view.sheet_cell_align.get(&cell_key).copied();
            let cell_num_fmt = view.sheet_cell_num_fmt.get(&cell_key).map(|s| s.as_str());

            let formatted_display = if is_error {
                raw_display.to_string()
            } else {
                format_cell_display(raw_display, cell_num_fmt)
            };

            let e_cell = entity.clone();

            let cell_bg = if is_editing {
                edit_cell_bg
            } else if is_sel {
                sel_cell_bg
            } else if is_error {
                error_cell_bg
            } else if let Some(bg) = cond_eval.as_ref().and_then(|ce| ce.bg_override) {
                bg
            } else if is_data_header {
                header_row_tint
            } else {
                theme.canvas_bg
            };

            let mut cell_el = h_flex()
                .id(("sheet-cell", r * total_cols + c))
                .relative()
                .w(cw)
                .h_full()
                .flex_shrink_0()
                .px(if is_sel || is_editing { 6.0 } else { 8.0 })
                .items_center()
                .overflow_hidden()
                .cursor(if is_editing {
                    CursorStyle::Text
                } else {
                    CursorStyle::Pointer
                })
                .bg(cell_bg)
                .when(is_sel || is_editing, |d| {
                    d.border_width(2.0).border_color(theme.kit.accent)
                })
                .on_click(move |_, win, app| {
                    e_cell.update(app, |this, tcx| {
                        if this.sheet_editing_cell == Some((r, c)) {
                            win.focus(&this.sheet_grid_focus);
                        } else {
                            let already_selected = this.selected_cell == (r, c);
                            this.select_sheet_cell(r, c, already_selected, Some(win), tcx);
                        }
                        tcx.notify();
                    });
                });

            if let Some((ratio, bar_col)) = cond_eval.as_ref().and_then(|ce| ce.data_bar_ratio) {
                cell_el = cell_el.child(
                    div()
                        .absolute()
                        .left(2.0)
                        .top(4.0)
                        .bottom(4.0)
                        .w(((cw - 6.0) * ratio).max(4.0))
                        .rounded(2.0)
                        .bg(bar_col),
                );
            }

            if is_editing {
                let edit_align_right = match cell_align {
                    Some(2) => true,
                    Some(_) => false,
                    None => {
                        !view.sheet_edit_buf.starts_with('=')
                            && parse_numeric(&view.sheet_edit_buf).is_some()
                    }
                };
                cell_el = cell_el.child(
                    CaretTextLine::new(view.sheet_edit_buf.clone())
                        .caret(Some(view.sheet_edit_caret))
                        .size(cell_font_px)
                        .weight(if cell_bold { 700 } else { 400 })
                        .italic(cell_italic)
                        .color(theme.kit.text_primary)
                        .caret_color(theme.kit.accent)
                        .align_right(edit_align_right),
                );
            } else if let Some((sp_kind, sp_vals)) = sparkline {
                cell_el = cell_el.child(sheet_extras::render_inline_sparkline(
                    sp_kind, &sp_vals, theme,
                ));
            } else {
                let align_mode = cell_align.unwrap_or({
                    if !is_error && (is_numeric || (is_formula && !raw_display.is_empty())) {
                        2
                    } else {
                        0
                    }
                });
                cell_el = match align_mode {
                    1 => cell_el.justify_center(),
                    2 => cell_el.justify_end(),
                    _ => cell_el.justify_start(),
                };

                let clipped_text = if formatted_display.chars().count() > 36 {
                    formatted_display.chars().take(36).collect::<String>()
                } else {
                    formatted_display
                };

                if !clipped_text.is_empty() {
                    let weight = if is_error || cell_bold {
                        700
                    } else if is_formula {
                        600
                    } else {
                        400
                    };
                    let fg_color = if is_error {
                        theme.kit.destructive
                    } else if let Some(fg) = cond_eval.as_ref().and_then(|ce| ce.fg_override) {
                        fg
                    } else if is_formula {
                        theme.kit.accent
                    } else {
                        theme.kit.text_primary
                    };
                    if cell_underline {
                        cell_el = cell_el.child(
                            v_flex()
                                .gap(1.0)
                                .child(
                                    text(clipped_text)
                                        .size(cell_font_px)
                                        .weight(weight)
                                        .italic(cell_italic)
                                        .color(fg_color),
                                )
                                .child(div().w_full().h(1.0).bg(fg_color)),
                        );
                    } else {
                        cell_el = cell_el.child(
                            text(clipped_text)
                                .size(cell_font_px)
                                .weight(weight)
                                .italic(cell_italic)
                                .color(fg_color),
                        );
                    }
                }

                if filter_on && is_data_header {
                    cell_el = cell_el.child(
                        div()
                            .absolute()
                            .right(4.0)
                            .top(8.0)
                            .child(icons::chevron_down(10.0, theme.kit.text_muted)),
                    );
                }

                if is_sel {
                    // Bottom-right selection fill-handle square
                    cell_el = cell_el.child(
                        div()
                            .absolute()
                            .right(0.0)
                            .bottom(0.0)
                            .w(5.0)
                            .h(5.0)
                            .bg(theme.kit.accent),
                    );
                }
            }

            if let Some(rsel) = remote_sel {
                let (peer_col, peer_tag) = sheet_extras::render_remote_cell_badge(rsel, theme);
                if !is_sel && !is_editing {
                    cell_el = cell_el.border_width(2.0).border_color(peer_col);
                }
                cell_el = cell_el.child(peer_tag);
            }

            row_el = row_el.child(cell_el);
        }

        rows_col = rows_col.child(row_el);
        if r == 0 && header_frozen {
            rows_col = rows_col.child(div().w_full().h(1.0).bg(theme.kit.border_strong));
        }
    }

    let e_grid_key = entity;
    v_flex()
        .id("sheet-grid")
        .w_full()
        .flex_1()
        .bg(theme.canvas_bg)
        .overflow_hidden()
        .track_focus(&view.sheet_grid_focus)
        .when(view.sheet_editing_cell.is_some(), |d| {
            d.a11y_role(jian_ui::accesskit::Role::TextInput)
        })
        .on_key_down(move |ev, _, app| {
            let cmd = ev.keystroke.modifiers.contains(Modifiers::META)
                || ev.keystroke.modifiers.contains(Modifiers::CONTROL);
            if cmd {
                match ev.keystroke.key.as_str() {
                    "b" => {
                        e_grid_key.update(app, |this, tcx| {
                            this.toggle_sheet_bold();
                            tcx.notify();
                        });
                        return true;
                    }
                    "i" => {
                        e_grid_key.update(app, |this, tcx| {
                            this.toggle_sheet_italic();
                            tcx.notify();
                        });
                        return true;
                    }
                    "u" => {
                        e_grid_key.update(app, |this, tcx| {
                            let (r, c) = this.selected_cell;
                            toggle_cell_underlined(this.active_sheet_tab_idx, r, c);
                            tcx.notify();
                        });
                        return true;
                    }
                    _ => {}
                }
            }
            e_grid_key.update(app, |this, tcx| {
                if this.handle_sheet_key(
                    &ev.keystroke.key,
                    &ev.raw_key,
                    ev.keystroke.modifiers,
                    tcx,
                ) {
                    tcx.notify();
                    true
                } else {
                    false
                }
            })
        })
        .child(rows_col)
}

#[allow(clippy::too_many_arguments)]
fn render_bottom_bar(
    sheets: &[Worksheet],
    tab_idx: usize,
    stats: SheetStats,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let header_bg = theme.sidebar_bg;
    let grid_line = theme.kit.border;
    let hover_bg = theme.hover_bg;
    let is_compact = profile.mode == LayoutMode::Compact;
    let is_expanded = profile.mode == LayoutMode::Expanded;

    let sheet_count = sheets.len();
    let e_add = entity.clone();
    let e_list = entity.clone();
    let next_idx = if sheet_count > 0 {
        (tab_idx + 1) % sheet_count
    } else {
        0
    };

    let mut left_tabs = h_flex()
        .flex_1()
        .h_full()
        .items_center()
        .gap(2.0)
        .overflow_hidden()
        .child(
            h_flex()
                .id("sheet-tab-add")
                .w(26.0)
                .h(26.0)
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(4.0)
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, win, app| {
                    e_add.update(app, |this, tcx| {
                        this.commit_sheet_inline_edit(tcx);
                        this.add_worksheet_tab(tcx);
                        win.focus(&this.sheet_grid_focus);
                        tcx.notify();
                    });
                })
                .child(icons::add(13.0, theme.kit.text_secondary)),
        )
        .child(
            h_flex()
                .id("sheet-tab-list")
                .w(26.0)
                .h(26.0)
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(4.0)
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, win, app| {
                    e_list.update(app, |this, tcx| {
                        this.commit_sheet_inline_edit(tcx);
                        this.active_sheet_tab_idx = next_idx;
                        this.select_sheet_cell(0, 0, false, Some(win), tcx);
                        tcx.notify();
                    });
                })
                .child(icons::list_view(14.0, theme.kit.text_secondary)),
        )
        .child(div().w(1.0).h(16.0).mx(4.0).flex_shrink_0().bg(grid_line));

    let mut tab_strip = h_flex().h_full().items_start().gap(2.0);
    for (i, sheet) in sheets.iter().enumerate() {
        let is_active = i == tab_idx;
        let e_tab = entity.clone();

        let tab_el = if is_active {
            h_flex()
                .id(("sheet-tab", i))
                .relative()
                .h(30.0)
                .px(14.0)
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .bg(theme.canvas_bg)
                .border_1()
                .border_color(grid_line)
                .rounded_corners([0.0, 0.0, 5.0, 5.0])
                .cursor_pointer()
                .child(
                    text(sheet.title.clone())
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.accent),
                )
                .child(
                    div()
                        .absolute()
                        .left(8.0)
                        .right(8.0)
                        .bottom(0.0)
                        .h(2.0)
                        .rounded(1.0)
                        .bg(theme.kit.accent),
                )
        } else {
            h_flex()
                .id(("sheet-tab", i))
                .h(30.0)
                .px(12.0)
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded_corners([0.0, 0.0, 5.0, 5.0])
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, win, app| {
                    e_tab.update(app, |this, tcx| {
                        this.commit_sheet_inline_edit(tcx);
                        this.active_sheet_tab_idx = i;
                        this.select_sheet_cell(0, 0, false, Some(win), tcx);
                        tcx.notify();
                    });
                })
                .child(
                    text(sheet.title.clone())
                        .size(12.0)
                        .weight(400)
                        .color(theme.kit.text_secondary),
                )
        };

        tab_strip = tab_strip.child(tab_el);
    }

    left_tabs = left_tabs.child(tab_strip);

    let sum_str = format_stat_number(stats.sum);
    let avg_str = format_stat_number(stats.avg);

    let mut right_stats = h_flex()
        .id("sheet-bottom-stats")
        .h_full()
        .pr(6.0)
        .gap(12.0)
        .flex_shrink_0()
        .items_center()
        .child(
            h_flex()
                .gap(4.0)
                .items_center()
                .child(text("计数").size(11.0).color(theme.kit.text_muted))
                .child(
                    text(stats.numeric_count.to_string())
                        .size(11.5)
                        .weight(600)
                        .color(theme.kit.text_primary),
                ),
        )
        .child(
            h_flex()
                .gap(4.0)
                .items_center()
                .child(text("求和").size(11.0).color(theme.kit.text_muted))
                .child(
                    text(sum_str)
                        .size(11.5)
                        .weight(600)
                        .color(theme.kit.text_primary),
                ),
        );

    if is_expanded {
        right_stats = right_stats
            .child(
                h_flex()
                    .gap(4.0)
                    .items_center()
                    .child(text("均值").size(11.0).color(theme.kit.text_muted))
                    .child(
                        text(avg_str)
                            .size(11.5)
                            .weight(500)
                            .color(theme.kit.text_secondary),
                    ),
            )
            .child(div().w(1.0).h(12.0).bg(grid_line))
            .child(text("100%").size(11.0).color(theme.kit.text_muted));
    }

    let mut bar = h_flex()
        .id("sheet-bottom-bar")
        .w_full()
        .h(34.0)
        .px(8.0)
        .gap(8.0)
        .flex_shrink_0()
        .items_center()
        .justify_between()
        .bg(header_bg)
        .overflow_hidden()
        .child(left_tabs);

    if !is_compact {
        bar = bar.child(right_stats);
    }

    bar
}

pub fn render_sheet_view(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let wb = view
        .snapshot
        .sheets
        .iter()
        .find(|s| s.doc_id == view.active_sheet_doc_id)
        .or_else(|| view.snapshot.sheets.first());

    let Some(wb) = wb else {
        return v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .bg(theme.canvas_bg)
            .child(text("暂无电子表格").size(13.0).color(theme.kit.text_muted));
    };

    let tab_idx = view
        .active_sheet_tab_idx
        .min(wb.sheets.len().saturating_sub(1));
    let Some(ws) = wb.sheets.get(tab_idx) else {
        return v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .bg(theme.canvas_bg)
            .child(text("暂无工作表").size(13.0).color(theme.kit.text_muted));
    };

    let (sel_r, sel_c) = view.selected_cell;
    let sel_a1 = format!("{}{}", col_index_to_letters(sel_c), sel_r + 1);
    let sel_cell = ws.get_cell(sel_r, sel_c);
    let sel_computed = sel_cell.map(|c|
        openlark_core::formats::display_value(&view.snapshot, view.active_sheet_doc_id, c).to_owned()
    ).unwrap_or_default();
    let sel_is_formula = sel_cell.is_some_and(|c| c.raw.starts_with('='));
    let stats = compute_sheet_stats(ws);
    let grid_line = theme.kit.border;
    let is_compact = profile.mode == LayoutMode::Compact;

    let active_formula_raw = if view.sheet_editing_cell.is_some() {
        view.sheet_edit_buf.clone()
    } else {
        cx.read_entity(&view.formula_input).value().to_string()
    };

    let toolbar = render_toolbar(
        view,
        tab_idx,
        profile,
        theme,
        entity.clone(),
        sel_r,
        sel_c,
        stats,
    );
    let formula_bar = render_formula_bar(
        view,
        theme,
        entity.clone(),
        sel_a1,
        sel_computed,
        sel_is_formula,
    );
    let grid = render_grid(view, ws, tab_idx, profile, theme, entity.clone());
    let bottom_bar = render_bottom_bar(&wb.sheets, tab_idx, stats, profile, theme, entity.clone());

    let mut body_row = h_flex().w_full().flex_1().overflow_hidden().child(grid);
    if let Some(side_panel) = sheet_extras::render_sheet_side_panel(view, ws, theme, entity.clone())
    {
        body_row = body_row
            .child(div().w(1.0).h_full().bg(grid_line))
            .child(side_panel);
    }

    let mut root = v_flex()
        .id("sheet-view")
        .size_full()
        .bg(theme.canvas_bg)
        .overflow_hidden()
        .child(toolbar)
        .child(hairline_h(grid_line));

    if !is_compact {
        root = root
            .child(sheet_extras::render_sheet_extras_bar(
                view,
                theme,
                entity.clone(),
            ))
            .child(hairline_h(grid_line));
    }

    root = root.child(formula_bar).child(hairline_h(grid_line));

    if let Some(ac) = sheet_extras::render_formula_autocomplete_bar(
        &active_formula_raw,
        view,
        theme,
        entity.clone(),
    ) {
        root = root.child(ac);
    }

    if let Some(ai_modal) = sheet_extras::render_ai_formula_modal(view, theme, entity.clone()) {
        root = root.child(ai_modal);
    }

    if let Some(flt_popup) =
        sheet_extras::render_column_filter_popup(view, ws, theme, entity.clone())
    {
        root = root.child(flt_popup);
    }

    if let Some(chart_card) =
        sheet_extras::render_floating_charts_overlay(view, ws, theme, entity.clone())
    {
        root = root.child(chart_card);
    }

    root.child(body_row)
        .child(hairline_h(grid_line))
        .child(bottom_bar)
}
