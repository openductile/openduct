// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

use super::super::select::BUDGET;
use super::*;

/// The tables of `html`, each read as `header` says, with or without links.
fn tables_with(html: &str, header: Header, links: bool, max_rows: usize) -> Vec<Table> {
    let page = Page::parse(html, false);
    let on_page = OnPage::of(&page);
    let base = Base::new("https://shop.example/list/caps".parse().unwrap());
    let reading = Reading {
        header,
        links,
        max_rows,
        base: &base,
    };
    let mut room = Room::new(1024 * 1024);
    let found = on_page.find(None, None, &mut Budget(BUDGET)).unwrap();
    found
        .iter()
        .map(|f| on_page.read(f.id, &reading, &mut room))
        .collect()
}

/// The first table of `html`, read as a step reads it by default.
fn table(html: &str) -> Table {
    tables_with(html, Header::Auto, false, 1_000)
        .into_iter()
        .next()
        .unwrap()
}

/// A table's rows, a missing link as `-`.
fn rows(t: &Table) -> Vec<Vec<&str>> {
    t.rows
        .iter()
        .map(|r| r.iter().map(|v| v.as_deref().unwrap_or("-")).collect())
        .collect()
}

#[test]
fn a_head_and_a_body_give_named_columns_and_rows_of_clean_text() {
    let t = table(
        "<table><caption>Caps</caption><thead><tr><th> Item </th><th>Unit&nbsp;price<br>(GBP)</th></tr></thead>\
         <tbody><tr><td>Waxed\n   cap</td><td>24.00</td></tr><tr><td>Tote &amp; bag</td><td> 18.50 </td></tr></tbody>\
         </table>",
    );
    assert_eq!(t.columns, ["Item", "Unit price (GBP)"]);
    assert_eq!(rows(&t), [["Waxed cap", "24.00"], ["Tote & bag", "18.50"]]);
    assert!(!t.cut && t.title.is_none());
}

#[test]
fn headers_down_the_first_column_are_values_and_a_corner_with_no_name_is_named_by_its_place() {
    let t = table(
        "<table><thead><tr><th></th><th>2025</th><th>2026</th></tr></thead><tbody>\
         <tr><th scope=row>Revenue</th><td>10</td><td>12</td></tr>\
         <tr><th scope=row>Costs</th><td>7</td><td>8</td></tr></tbody></table>",
    );
    assert_eq!(t.columns, ["Column 1", "2025", "2026"]);
    assert_eq!(rows(&t), [["Revenue", "10", "12"], ["Costs", "7", "8"]]);
    // No head: the row of <th> at the top names the columns; a <th> starting a row below it is a value.
    let t = table(
        "<table><tr><th>Country</th><th>Capital</th></tr><tr><th>France</th><td>Paris</td></tr>\
         <tr><th>Japan</th><td>Tokyo</td></tr></table>",
    );
    assert_eq!(t.columns, ["Country", "Capital"]);
    assert_eq!(rows(&t), [["France", "Paris"], ["Japan", "Tokyo"]]);
    // A table of names and values down the side has no header row: its columns are named by their place.
    let t =
        table("<table><tr><th>Weight</th><td>1.2 kg</td></tr><tr><th>Colour</th><td>Blue</td></tr></table>");
    assert_eq!(t.columns, ["Column 1", "Column 2"]);
    assert_eq!(rows(&t), [["Weight", "1.2 kg"], ["Colour", "Blue"]]);
    // A table all of <th> has its first row as its header.
    let t = table("<table><tr><th>a</th><th>b</th></tr><tr><th>c</th><th>d</th></tr></table>");
    assert_eq!(t.columns, ["a", "b"]);
    assert_eq!(rows(&t), [["c", "d"]]);
}

#[test]
fn cells_that_span_columns_and_rows_land_under_each_column_they_cover() {
    let t = table(
        "<table><thead><tr><th rowspan=2>Country</th><th colspan=2>Population (m)</th><th rowspan=2>City</th></tr>\
         <tr><th>2010</th><th>2020</th></tr></thead><tbody>\
         <tr><td rowspan=2>France</td><td>65.0</td><td>67.4</td><td>Paris</td></tr>\
         <tr><td colspan=2>n/a</td><td>Lyon</td></tr>\
         <tr><td>Japan</td><td rowspan=0>128.1</td><td>126.1</td><td>Tokyo</td></tr>\
         <tr><td>Peru</td><td>33.0</td><td>Lima</td></tr></tbody></table>",
    );
    assert_eq!(
        t.columns,
        ["Country", "Population (m) 2010", "Population (m) 2020", "City"]
    );
    assert_eq!(
        rows(&t),
        [
            ["France", "65.0", "67.4", "Paris"],
            ["France", "n/a", "n/a", "Lyon"],
            ["Japan", "128.1", "126.1", "Tokyo"],
            ["Peru", "128.1", "33.0", "Lima"],
        ]
    );
    // A span does not run from the head into the body, nor past its own group.
    let t = table(
        "<table><thead><tr><th rowspan=5>A</th><th>B</th></tr></thead><tbody><tr><td>1</td><td>2</td></tr>\
         </tbody></table>",
    );
    assert_eq!(rows(&t), [["1", "2"]]);
}

#[test]
fn missing_cells_are_empty_and_a_longer_row_adds_a_column() {
    let t = table(
        "<table><tr><th>A</th><th>B</th><th>C</th></tr><tr><td>1</td></tr><tr></tr>\
         <tr><td>2</td><td>3</td><td>4</td><td>5</td></tr><tr><td></td><td> </td></tr></table>",
    );
    assert_eq!(t.columns, ["A", "B", "C", "Column 4"]);
    assert_eq!(rows(&t), [["1", "", "", ""], ["2", "3", "4", "5"]]);
}

#[test]
fn a_table_inside_another_is_a_table_of_its_own() {
    let html = "<table><tr><th>Name</th><th>Sizes</th></tr><tr><td>Cap</td><td>Waxed <table><tr><th>Size</th>\
                <th>Stock</th></tr><tr><td>M</td><td>4</td></tr><tr><td>L</td><td>0</td></tr></table></td></tr>\
                <tr><td>Tote</td><td>One size</td></tr></table>";
    let all = tables_with(html, Header::Auto, false, 1_000);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].columns, ["Name", "Sizes"]);
    assert_eq!(rows(&all[0]), [["Cap", "Waxed"], ["Tote", "One size"]]);
    assert_eq!(all[1].columns, ["Size", "Stock"]);
    assert_eq!(rows(&all[1]), [["M", "4"], ["L", "0"]]);
}

#[test]
fn tables_are_found_by_place_selector_caption_and_heading() {
    let html = "<h1>Shop</h1><h2>Opening hours</h2><table id=hours><tr><td>Mon</td><td>9-5</td></tr></table>\
                <h2>Prices</h2><div class=prices><table id=caps><caption>Caps <b>2026</b></caption>\
                <tr><td>Cap</td><td>24</td></tr></table><p>And:</p><table><tr><td>Tote</td><td>18</td></tr></table>\
                </div><template><table><tr><td>never shown</td></tr></table></template>\
                <table hidden><tr><td>hidden</td></tr></table>";
    let page = Page::parse(html, false);
    let on_page = OnPage::of(&page);
    let find = |within: Option<&str>, caption: Option<&str>| -> Vec<usize> {
        let selector = within.map(|w| Selector::parse(w).unwrap());
        on_page
            .find(selector.as_ref(), caption, &mut Budget(BUDGET))
            .unwrap()
            .iter()
            .map(|f| f.number)
            .collect()
    };
    assert_eq!(find(None, None), [1, 2, 3], "hidden tables are not counted");
    assert_eq!(find(Some("#caps"), None), [2]);
    assert_eq!(find(Some(".prices"), None), [2, 3]);
    assert_eq!(find(Some("div, table"), None), [1, 2, 3]);
    assert_eq!(find(Some("ul"), None), Vec::<usize>::new());
    assert_eq!(find(None, Some("OPENING  hours")), [1]);
    assert_eq!(find(None, Some("caps 2026")), [2]);
    assert_eq!(find(None, Some("prices")), [2, 3]);
    assert_eq!(find(None, Some("refunds")), Vec::<usize>::new());
    let found = on_page.find(None, None, &mut Budget(BUDGET)).unwrap();
    assert_eq!(found[1].caption.as_deref(), Some("Caps 2026"));
    assert_eq!(found[1].heading.as_deref(), Some("Prices"));
    assert_eq!(found[0].caption, None);
    assert_eq!(found[0].heading.as_deref(), Some("Opening hours"));
}

#[test]
fn entities_are_read_and_what_is_never_shown_left_out() {
    let t = table(
        "<table><tr><th>Name</th><th>Price</th><th>Note</th></tr><tr><td>Caf&eacute; &amp; bar</td>\
         <td><span style=\"display:none\">0012</span>&#8364;12&nbsp;</td><td>&lt;b&gt; <script>x()</script>\
         <button>Sort</button>new</td></tr></table>",
    );
    assert_eq!(rows(&t), [["Café & bar", "€12", "<b> new"]]);
}

#[test]
fn an_empty_table_gives_no_rows() {
    let t = table("<table></table>");
    assert!(t.columns.is_empty() && t.rows.is_empty() && !t.cut);
    let t = table("<table><tr><th>A</th><th>B</th></tr></table>");
    assert_eq!(t.columns, ["A", "B"]);
    assert!(t.rows.is_empty());
}

#[test]
fn a_title_across_the_top_and_sections_across_the_body_are_not_columns() {
    let t = table(
        "<table><tr><th colspan=3>Prices 2026</th></tr><tr><th>Item</th><th>Price</th><th>Stock</th></tr>\
         <tr><th colspan=3>Hats</th></tr><tr><td>Cap</td><td>24</td><td>yes</td></tr>\
         <tr><td colspan=3><b>Bags</b></td></tr><tr><td>Tote</td><td>18</td><td>no</td></tr></table>",
    );
    assert_eq!(t.title.as_deref(), Some("Prices 2026"));
    assert_eq!(t.columns, ["Item", "Price", "Stock"]);
    assert_eq!(
        rows(&t),
        [
            ["Hats", "", ""],
            ["Cap", "24", "yes"],
            ["Bags", "", ""],
            ["Tote", "18", "no"]
        ]
    );
    // A cell spanning past the last column a cell starts in adds no column; rows a </tr> ends but no <tr> starts
    // are rows, as a browser has them.
    let t = table(
        "<table><thead><tr><th>Country</th><th>Currency</th><th>Rate</th></tr></thead>\
         <tr><th>Japan</th><td>Yen</td><td>155.2</td></tr><th colspan=8>Memo:</th></tr>\
         <th>United States</th><td>Dollar</td><td colspan=7>&nbsp;</td></tr></table>",
    );
    assert_eq!(t.columns, ["Country", "Currency", "Rate"]);
    assert_eq!(
        rows(&t),
        [
            ["Japan", "Yen", "155.2"],
            ["Memo:", "", ""],
            ["United States", "Dollar", ""]
        ]
    );
}

#[test]
fn names_twice_are_told_apart_and_links_are_given_at_their_full_address() {
    let html = "<table><tr><th>Price</th><th>Price</th><th></th><th>Name</th></tr>\
                <tr><td>1</td><td>2</td><td>3</td><td><a href=\"/caps/1\">Cap</a> <a href=\"/x\">x</a></td></tr>\
                <tr><td>4</td><td>5</td><td>6</td><td>Tote</td></tr></table>";
    let t = &tables_with(html, Header::Auto, true, 1_000)[0];
    assert_eq!(t.columns, ["Price", "Price 2", "Column 3", "Name", "Name link"]);
    assert_eq!(
        rows(t),
        [
            ["1", "2", "3", "Cap x", "https://shop.example/caps/1"],
            ["4", "5", "6", "Tote", "-"]
        ]
    );
    let t = &tables_with(html, Header::Auto, false, 1_000)[0];
    assert_eq!(t.columns.len(), 4, "links only when asked");
}

#[test]
fn the_head_comes_first_and_the_foot_last_wherever_they_are_written() {
    let t = table(
        "<table><tfoot><tr><td>Total</td><td>42</td></tr></tfoot><tbody><tr><td>Cap</td><td>24</td></tr></tbody>\
         <thead><tr><th>Item</th><th>Price</th></tr></thead><tbody><tr><td>Tote</td><td>18</td></tr></tbody></table>",
    );
    assert_eq!(t.columns, ["Item", "Price"]);
    assert_eq!(rows(&t), [["Cap", "24"], ["Tote", "18"], ["Total", "42"]]);
}

#[test]
fn the_header_is_the_first_row_or_none_when_asked() {
    let html = "<table><tr><td>Name</td><td>Price</td></tr><tr><th>Cap</th><td>24</td></tr></table>";
    let first = &tables_with(html, Header::FirstRow, false, 1_000)[0];
    assert_eq!(first.columns, ["Name", "Price"]);
    assert_eq!(rows(first), [["Cap", "24"]]);
    let none = &tables_with(html, Header::None, false, 1_000)[0];
    assert_eq!(none.columns, ["Column 1", "Column 2"]);
    assert_eq!(rows(none), [["Name", "Price"], ["Cap", "24"]]);
    // With no <th> at all, the first row names the columns by default.
    let auto = table("<table><tr><td>Name</td><td>Price</td></tr><tr><td>Cap</td><td>24</td></tr></table>");
    assert_eq!(auto.columns, ["Name", "Price"]);
}

#[test]
fn a_huge_table_is_bounded() {
    let mut html = String::from("<table><tr><th>N</th><th>Square</th><th>Text</th></tr>");
    for n in 0..5_000 {
        html.push_str(&format!(
            "<tr><td>{n}</td><td>{}</td><td>row {n}</td></tr>",
            n * n
        ));
    }
    html.push_str("</table>");
    let t = &tables_with(&html, Header::Auto, false, 100)[0];
    assert_eq!(t.rows.len(), 100);
    assert!(t.cut);
    assert_eq!(rows(t)[99], ["99", "9801", "row 99"]);
    // The bytes a step gives are bounded across its tables.
    let page = Page::parse(&html, false);
    let on_page = OnPage::of(&page);
    let base = Base::none();
    let reading = Reading {
        header: Header::Auto,
        links: false,
        max_rows: 5_000,
        base: &base,
    };
    let mut room = Room::new(10_000);
    let t = on_page.read(page.first("table").unwrap(), &reading, &mut room);
    assert!(
        t.cut && t.rows.len() > 100 && t.rows.len() < 300,
        "{}",
        t.rows.len()
    );
    // Spans past HTML's own limits are cut to them, a table's columns are bounded, and so are the places laid out.
    let wide = "<table><tr><td colspan=99999999999999999999999 rowspan=70000>x</td><td>y</td></tr>\
                <tr><td>z</td></tr></table>";
    let t = table(wide);
    assert!(t.cut);
    assert_eq!(t.columns, ["x"]);
    assert_eq!(rows(&t), [["x"]]);
    let mut room = Room::new(1024 * 1024);
    room.cells = 3;
    let page = Page::parse(wide, false);
    let t = OnPage::of(&page).read(page.first("table").unwrap(), &reading, &mut room);
    assert!(t.cut && t.rows.is_empty());
}
