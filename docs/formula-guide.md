# Formulas

A field in a workflow is text, sent as you wrote it. What is between `{{` and `}}` is a formula, and is worked out for
each run. A workflow file says so at its top, with `format: 2`; one made in the studio has it already.

```yaml
format: 2
name: New order
trigger: { webhook: {} }
steps:
  - name: tell
    slack:
      credential: team
      channel: "#orders"                                # text
      text: "Order {{ order }} for {{ customer.name }}"   # text, with two formulas in it
```

Every example on this page was run before it was written down, on this order:

```json
{
  "order": "A-1042",
  "placed": "2026-09-14T15:42:10Z",
  "customer": { "name": "  sam lee ", "email": " Sam.Lee@Example.com ", "country": "CA" },
  "lines": [ { "sku": "TOTE", "qty": 2, "price": 19.5 }, { "sku": "MUG", "qty": 1, "price": 12 } ]
}
```

- [The basics](#the-basics)
- [Text](#text) · [Numbers](#numbers) · [Choosing](#choosing) · [Blanks](#blanks) · [Dates](#dates)
- [Lists and tables](#lists-and-tables)
- [The lower-case names](#the-lower-case-names) · [XML and compressed text](#xml-and-compressed-text)
- [Matching what people type](#matching-what-people-type) · [Numbers and dates as a document writes them](#numbers-and-dates-as-a-document-writes-them) · [Links, and text a spreadsheet would run](#links-and-text-a-spreadsheet-would-run)
- [Every function](#every-function) · [What catches people out](#what-catches-people-out)
- [Workflows made before formulas](#workflows-made-before-formulas)
- [What is not there yet](#what-is-not-there-yet)

## The basics

- **A field's name is its value.** `order` is the order's number; `customer.name` is a field inside a field;
  `lines[0]` is the first line (counted from 0, and from the end with `-1`).
- **What earlier steps gave** is `steps.<step's name>`, as `steps.stock.in_stock`. In a loop, `item` is this round's
  item and `index` its place. `value` is the whole record the run started with, when you want it all.
- **A name that is not plain letters and digits is in single quotes**: `customer.'cost-center'`, `'x-request-id'`.
- **Text is in double quotes**, and `&` joins: `"Order " & order`. A quote inside text is written twice: `"say ""hi"""`.
- **Names of functions are in any case**: `If`, `IF` and `if` are the same.
- **A field that is one `{{ }}` and nothing else gives its value as it is**: a number stays a number, a list a list, a
  record a record. With any text beside it, the field is text, and a blank adds nothing to it.
- **`=` at the start of a field is text**, like any other letter. In a formula, `=` compares.
- **To write two braces as text**, put them in a formula's text: `{{ "{{" }}`.
- **In a YAML file**, put a field with a formula in it in quotes: double ones, or single ones when the formula has
  double quotes of its own: `text: '{{ If(paid, "paid", "open") }}'`.

## Text

| Formula | Gives |
|---|---|
| `{{ "Order " & order & " for " & Proper(Trim(customer.name)) }}` | `"Order A-1042 for Sam Lee"` |
| `{{ Lower(Trim(customer.email)) }}` | `"sam.lee@example.com"` |
| `{{ Concat(lines, sku, ", ") }}` | `"TOTE, MUG"` |

## Numbers

| Formula | Gives |
|---|---|
| `{{ Sum(lines, qty * price) }}` | `51` |
| `{{ Text(Sum(lines, qty * price), "$#,##0.00") }}` | `"$51.00"` |
| `{{ With({ sub: Sum(lines, qty * price) }, Round(sub * 1.05, 2)) }}` | `53.55` |
| `{{ Text(1234.5, "#,##0.00", "de-DE") }}` | `"1.234,50"` |
| `{{ RandBetween(1, 6) <= 6 }}` | `true` |

Numbers are exact decimals: `0.1 + 0.2` is `0.3`. `With` gives a name to something worked out once, to use it
several times. `Text` writes a number as a layout of `#`, `0`, `,` and `.` says; a language as a third value puts a
comma before the decimals and a point between the thousands, for German, Spanish, Italian, Dutch, Portuguese,
Turkish, Indonesian and Danish (`"de-DE"`, `"pt-BR"`). `Rand()` is a number from 0 up to 1 that nobody chose, and
`RandBetween(low, high)` a whole one from `low` to `high`, both included.

## Choosing

| Formula | Gives |
|---|---|
| `{{ If(Sum(lines, qty * price) >= 50, "ships free", "add shipping") }}` | `"ships free"` |
| `{{ Ifs(customer.country = "CA", "Canada", customer.country = "US", "United States", true, "Elsewhere") }}` | `"Canada"` |

Compare with `=`, `<>`, `<`, `<=`, `>`, `>=`. Join conditions with `And(a, b)`, `Or(a, b)` and `Not(a)`.

## Blanks

A field that is not there is blank; so is one that is empty.

| Formula | Gives |
|---|---|
| `{{ IsBlank(customer.phone) }}` | `true` |
| `{{ Coalesce(customer.phone, "no phone") }}` | `"no phone"` |

A blank joined into text adds nothing. A blank in arithmetic makes the answer blank.

## Dates

| Formula | Gives |
|---|---|
| `{{ Text(DateValue(placed), "d MMM yyyy") }}` | `"14 Sep 2026"` |
| `{{ Text(DateAdd(DateValue(placed), 30, "days"), "yyyy-MM-dd") }}` | `"2026-10-14"` |
| `{{ DateDiff(DateValue(placed), DateValue("2026-10-01"), "days") }}` | `17` |
| `{{ Text(DateTimeValue(placed), "EEEE, MMM d, h:mm a") }}` | `"Monday, Sep 14, 3:42 PM"` |
| `{{ Text(DateTimeValue(placed), "yyyy-MM-dd HH:mm", { timeZone: "America/New_York" }) }}` | `"2026-09-14 11:42"` |
| `{{ Text(DateValue("09/14/2026", "MM/dd/yyyy"), "yyyy-MM-dd") }}` | `"2026-09-14"` |
| `{{ Text(DateTime(2026, 9, 14, 8, 30, 0), "yyyy-MM-dd'T'HH:mm:ss") }}` | `"2026-09-14T08:30:00"` |
| `{{ Time(17, 30) }}` | `"17:30:00.000"` |
| `{{ Text(DateTimeValue(placed), "hh:mm") & " or " & Text(DateTimeValue(placed), "HH:mm") }}` | `"03:42 or 15:42"` |
| `{{ Text(DateAdd(Date(2026, 1, 31), 1, "months"), "yyyy-MM-dd") }}` | `"2026-02-28"` |
| `{{ Text(DateAdd(Date(2028, 2, 29), 1, "years"), "yyyy-MM-dd") }}` | `"2029-02-28"` |

Times are UTC. `ConvertTimeZone(time, "Europe/London")` gives the clock time in a zone, to write with `Text`; `Text`
itself writes a time by a zone's clock when its third value names one: `{ timeZone: "America/New_York" }`.

A date's layout is made of letters: `yyyy` the year (`yy` its last two digits), `MM` the month (`M` without a leading
zero, `MMM` its short name, `MMMM` its name), `dd` the day, `EEEE` the day's name (`EEE` its short name), `HH` the
hour of the day (0 to 23), `h` the hour of a 12-hour clock (1 to 12) - with or without `a` (AM or PM) beside it -
`mm` the minutes and `ss` the seconds; `HH` and `hh` have a leading zero. Words between single
quotes are written as they are. `DateValue` and `DateTimeValue` read a text by the same letters when a layout is
their second value - a run of two or more letters takes at most that many digits, so `yyyyMMdd` reads `20260914` -
and refuse a text that is not written so. `DateTime(year, month, day, hour, minute, second)` makes a moment of its
parts, midnight when the time is left out.

A date or a time there is none of is refused, never carried over into the next month, day or hour: `Date(2026, 2,
30)`, `DateTime(2026, 13, 1)`, hour 24 or minute 60, and `DateValue("30/02/2026", "dd/MM/yyyy")` each fail the step,
saying which part is out of range (*day 30: February 2026 has days 1 to 28*).

Adding months, quarters or years (`DateAdd`, `EDate`, `add_time`) keeps the day of the month where the month it
lands in has it, and takes that month's last day where it has not: a month after 31 January is 28 February (29 in a
leap year), a year after 29 February is 28 February, and a month before 31 March is 28 February too. So a month on
and a month back is not always the day it started from. Days and weeks are counted, never cut short. `Time(hour, minute, second, thousandths)` and `TimeValue` give a time of day as text,
`17:30:00.000`.

## Lists and tables

Inside a list function, a row's fields are named directly: in `Sum(lines, qty * price)`, `qty` and `price` are each
line's own.

| Formula | Gives |
|---|---|
| `{{ ForAll(lines, sku) }}` | `["TOTE", "MUG"]` |
| `{{ Filter(lines, qty > 1) }}` | the TOTE line |
| `{{ CountRows(lines) }}` | `2` |
| `{{ Lookup(lines, sku = "MUG").price }}` | `12` |
| `{{ ForAll(Sort(lines, price, "desc"), sku) }}` | `["TOTE", "MUG"]` |
| `{{ { id: order, items: CountRows(lines) } }}` | `{"id": "A-1042", "items": 2}` |
| `{{ Lookup(lines, sku = "MUG", price) }}` | `12` |
| `{{ ForAll(AddColumns(lines, "total", qty * price), total) }}` | `[39, 12]` |
| `{{ ShowColumns(lines, "sku", "qty") }}` | `[{"sku": "TOTE", "qty": 2}, {"sku": "MUG", "qty": 1}]` |
| `{{ RenameColumns(ShowColumns(lines, "sku", "qty"), "qty", "quantity") }}` | `[{"sku": "TOTE", "quantity": 2}, {"sku": "MUG", "quantity": 1}]` |
| `{{ DropColumns(lines, "price", "qty") }}` | `[{"sku": "TOTE"}, {"sku": "MUG"}]` |
| `{{ Column(customer, "coun" & "try") }}` | `"CA"` |
| `{{ ColumnNames(ShowColumns(lines, "sku", "price")) }}` | `["sku", "price"]` |
| `{{ JSON({ sku: "MUG", qty: 1 }) }}` | `"{\"sku\":\"MUG\",\"qty\":1}"` |
| `{{ JSON(customer) }}` | `"{\"name\":\"  sam lee \",\"email\":\" Sam.Lee@Example.com \",\"country\":\"CA\"}"` |
| `{{ ColumnNames(lines) }}` | `["sku", "qty", "price"]` |
| `{{ CanonicalJSON({ sku: "MUG", qty: 1.50 }) }}` | `"{\"qty\":1.5,\"sku\":\"MUG\"}"` |
| `{{ Left(sha256(CanonicalJSON(value)), 12) = Left(sha256(CanonicalJSON(ParseJSON(JSON(value)))), 12) }}` | `true` |

To name the row yourself - when a loop is inside a loop - write `ForAll(lines As line, line.sku)`.

A table is a list of records, and its columns are their fields. `AddColumns(rows, "name", value, ...)` gives each
row a column worked out from the row, a column added earlier in reach of the next; `RenameColumns(rows, "old",
"new", ...)` keeps a column's place; `ShowColumns` keeps only the columns named, in the order named, and
`DropColumns` every column but those. `Column(record, name)` reads a field by a name worked out as the formula runs,
and `ColumnNames(record)` gives a record's names (of a table, its first row's). A row that is not a record is left as
it is, and no table at all stays blank. With a third value, `Lookup` gives that value for the row it finds instead
of the row.

**A record keeps the order of its fields**: the order they arrived in for what a message, an answer, a row or a
file holds, and the order written for a record written in a formula. `JSON`, `ToXML`, `keys`, `values`,
`ColumnNames` and going through a record by its names all follow it. It is plain arrival order: a name that reads as
a number is not moved in front. When incoming JSON has one name twice, the field keeps its first place and its last
value. Two records with the same fields in another order are equal (`=`).

**For a duplicate-check key or a digest, use `CanonicalJSON(value)`** (also `canonical_json`): the value as JSON text
that is the same whatever order its fields arrived in - the names of every record sorted, no spaces, a number
without the zeros that say nothing (`1.50` is `1.5`), a time as ISO 8601 in UTC. `sha256(CanonicalJSON(value))` is
then one key for one event, however its sender ordered the fields; `sha256(JSON(value))` is not. A list keeps its
order, which is part of what it says. To check a signature, use the text the sender signed, never a text written
again from the record.

## The lower-case names

Formulas are also written with lower-case names joined by `_`. They give the same answers as the capitalised ones. A time is read and written with a format such as `%Y-%m-%d %H:%M`, and in a time
zone when one is given. `starts_with` and `ends_with` mind the letters' case, where `StartsWith` and `EndsWith` do not.

| Formula | Gives |
|---|---|
| `{{ title(trim(customer.name)) }}` | `"Sam Lee"` |
| `{{ contains(lower(customer.email), "@example.com") }}` | `true` |
| `{{ starts_with(order, "A-") }}` | `true` |
| `{{ pad_left(substring(order, 2), 8, "0") }}` | `"00001042"` |
| `{{ replace(order, "-", "/") }}` | `"A/1042"` |
| `{{ join(map(lines, l -> l.sku), " + ") }}` | `"TOTE + MUG"` |
| `{{ fixed(Sum(lines, qty * price), 2) }}` | `"51.00"` |
| `{{ to_number("19.90") + 1 }}` | `20.9` |
| `{{ regex_extract(order, "\d+") }}` | `"1042"` |
| `{{ regex_replace("2026-09-14", "(\d+)-(\d+)-(\d+)", "$3/$2/$1") }}` | `"14/09/2026"` |
| `{{ format_time(placed, "%d/%m/%Y %H:%M", "Asia/Tokyo") }}` | `"15/09/2026 00:42"` |
| `{{ format_time(add_time(placed, 30, "days"), "%Y-%m-%d") }}` | `"2026-10-14"` |
| `{{ diff_time(parse_time("2026-10-01T00:00:00Z"), placed, "days") }}` | `17` |
| `{{ format_time(parse_time("15/09/2026 10:30", "%d/%m/%Y %H:%M", "Europe/Paris")) }}` | `"2026-09-15T08:30:00Z"` |
| `{{ format_time(trunc_time(placed, "week")) }}` | `"2026-09-14T00:00:00Z"` |
| `{{ to_unix(placed) }}` | `1789400530` |
| `{{ Hour(placed, "Asia/Tokyo") }}` | `0` |
| `{{ case(customer.country = "CA", "Canada", "Elsewhere") }}` | `"Canada"` |
| `{{ find(lines, l -> l.qty > 1).sku }}` | `"TOTE"` |
| `{{ get(customer, "country", "unknown") }}` | `"CA"` |
| `{{ omit(customer, "name", "email") }}` | `{"country": "CA"}` |
| `{{ merge(customer, { country: "US" }).country }}` | `"US"` |
| `{{ reverse(unique(["CA", "US", "CA"])) }}` | `["US", "CA"]` |
| `{{ is_null(customer.phone) }}` | `true` |
| `{{ sha256("abc") }}` | `"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"` |
| `{{ hmac_sha256("The quick brown fox jumps over the lazy dog", "key") }}` | `"f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"` |
| `{{ Len(uuid()) }}` | `36` |

`Hour`, `Day`, `Weekday` and the other parts of a date take a time zone the same way, as a second value.

## Digests, signatures and codes

`Hash` makes a digest - SHA-256, or `"sha1"`, `"sha384"`, `"sha512"` or `"md5"` - in hex, or in Base64 with
`"base64"`; `Md5` is `Hash` with `"md5"`, as a mailing list's member address wants it. `Hmac` signs a text with a key
in the same digests and encodings, as most webhooks and many APIs sign requests. `RandomText(length, kind?)` takes
its characters from the operating system's randomness: `"alphanumeric"` (the default), `"letters"`, `"digits"`,
`"hex"` or `"password"`, 1 to 1024 of them. `Totp(secret, digits?, period?, at?)` is the code an authenticator app
shows for a Base32 secret (RFC 6238): 6 digits and a new one every 30 seconds unless said, now or at the time `at`.
MD5 and SHA-1 are for matching and services that ask for them, never to keep a secret.

| Formula | Gives |
|---|---|
| `{{ Md5(Lower("Ada@Example.com")) }}` | `"3e3417d7ef77d5932a6734b916515ed5"` |
| `{{ Hash("abc", "sha1") }}` | `"a9993e364706816aba3e25717850c26c9cd0d89d"` |
| `{{ Hash("abc", "sha256", "base64") }}` | `"ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0="` |
| `{{ Hmac("what do ya want for nothing?", "Jefe") }}` | `"5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"` |
| `{{ Hmac("what do ya want for nothing?", "Jefe", "sha512", "base64") }}` | `"Fkt6e/z4GeLjlfvnO1bgo4e9ZCIugx/WECcM1+olBVSXWL91wFqZSm0DT2X48Ob9yuqxo01Ka0tjbgcKOLznNw=="` |
| `{{ Len(RandomText(24)) }}` | `24` |
| `{{ Totp("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ", 6, 30, 59) }}` | `"287082"` |

## XML and compressed text

An XML document becomes a record: its top element is the record's one field, attributes are fields starting with `@`,
and an element that repeats is a list. A namespace's prefix is dropped, so `soap:Body` is `Body`. A document is read
only as far as it is safe to: a DOCTYPE is passed over unread, and a document is at most 200 levels deep.

| Formula | Gives |
|---|---|
| `{{ ParseXML("<po id=""7""><sku>A</sku><sku>B</sku></po>").po.sku }}` | `["A", "B"]` |
| `{{ ParseXML("<po id=""7""><sku>A</sku></po>").po.'@id' }}` | `"7"` |
| `{{ XPath("<r><i>1</i><i>2</i></r>", "//i[2]") }}` | `"2"` |
| `{{ ToXML({ note: { to: customer.country } }) }}` | `"<?xml version=\"1.0\" encoding=\"UTF-8\"?><note><to>CA</to></note>"` |
| `{{ Decompress(Compress(order)) }}` | `"A-1042"` |

`XPath` finds `//name`, `/a/b`, `name[2]`, `name[last()]`, `name[@id="7"]`, `name[child="text"]`, `*`, `@id` and
`text()`; nothing found is blank, one thing is itself, and several are a list. `Compress` gives gzip as Base64 text, and
`Decompress` never gives back more than a text may hold, whatever the compressed text claims.

## Matching what people type

People type a name without its accent, with a letter missed, or with two letters swapped. Three functions match what
was typed to what a list holds, with no model:

- `unaccent(text)` takes the accents off: Latin, Greek and Cyrillic letters lose their marks (`ß` is `ss`, `æ` is
  `ae`, `ø` is `o`); other scripts stay as they are.
- `similarity(a, b)` says how alike two texts are, from 0 to 1: the share of their three-letter pieces that both
  have, accents and case aside (the measure of PostgreSQL's `pg_trgm`). A blank is like nothing.
- `edit_distance(a, b)` counts the fewest slips of the keyboard between two texts: a letter added, left out or
  mistyped, or two neighbours swapped. It minds the letters as written, so lower the case and take the accents off
  first when they should not count; texts of up to 1,000 letters.

| Formula | Gives |
|---|---|
| `{{ unaccent("Dipirona Sódica") }}` | `"Dipirona Sodica"` |
| `{{ similarity("dipirona sodica", "Dipirona Sódica") }}` | `1` |
| `{{ similarity("word", "words") }}` | `0.571429` |
| `{{ edit_distance("teh", "the") }}` | `1` |
| `{{ edit_distance(lower(unaccent("Sam Lée")), lower(trim(customer.name))) }}` | `0` |
| `{{ find(lines, l -> similarity(l.sku, "totte") > 0.4).sku }}` | `"TOTE"` |

To rank a whole list by them and take the best, the [match step](studio/data-steps.md#finding-the-row-people-meant)
does it in one step.

## Numbers and dates as a document writes them

`1.250,00` is 1250 on a German invoice, and `1,250.00` is the same amount on an American one; `03/04/2026` is 3 April
or 4 March. A formula says which, or finds out from the page:

- `value(text, style)` reads a number in the style given: `"1,234.56"`, `"1.234,56"`, `"1 234,56"`, `"1'234.56"`, or
  a language (`"de-DE"`). A currency's sign or code around it is left out; brackets, or a minus before or after, make
  it negative. A text that does not fit the style is refused, never guessed at.
- `number_style(text)` finds the style from a page's own text, as `{style, sure, examples}`. `sure` is false when
  its numbers disagree or none of them settles it.
- `amounts_in(text, style)` gives every number the text writes, read in the style, each once; the parts of dates and
  times of day are left out. It tells whether a number a model read is one the page really writes.
- `date_order(text)` finds whether a page's numeric dates put the day or the month first, as
  `{order, sure, examples}`: `day_first`, `month_first` or `unknown`. Dates with the year first are not looked at.
- `DateValue(text, order)` reads a date written in numbers as `"day_first"` or `"month_first"`, with `/`, `.` or `-`
  between its parts; a year of two digits is of this century.

| Formula | Gives |
|---|---|
| `{{ value("€ 1.250,00", "1.234,56") }}` | `1250` |
| `{{ value("1.250", "1,234.56") }}` | `1.25` |
| `{{ value("(1 250,50)", "1 234,56") }}` | `-1250.5` |
| `{{ number_style("Gesamt 1.487,50 EUR").style }}` | `"1.234,56"` |
| `{{ number_style("Total 1,487.50 USD").sure }}` | `true` |
| `{{ amounts_in("Netto 1.250,00 MwSt 237,50", "1.234,56") }}` | `[1250, 237.5]` |
| `{{ contains(amounts_in("Netto 1.250,00 MwSt 237,50", "1.234,56"), 1.25) }}` | `false` |
| `{{ date_order("due 25/04/2026").order }}` | `"day_first"` |
| `{{ date_order("due 03/04/2026").sure }}` | `false` |
| `{{ Text(DateValue("03/04/2026", "day_first"), "yyyy-MM-dd") }}` | `"2026-04-03"` |
| `{{ Text(DateValue("03/04/2026", "month_first"), "yyyy-MM-dd") }}` | `"2026-03-04"` |

Indian grouping (`1,23,456.78`) reads in the point style: grouping marks are dropped and the decimal mark decides.

## Links, and text a spreadsheet would run

`links_in(text)` gives the web addresses (`http://`, `https://`) a text holds, in order, each as
`{url, start, length, byte_start, byte_end}`: where it starts in characters (the first is 1) and how long it is, and
where it is in the text's UTF-8 bytes (the first is 0, the end not included), as a service that marks links in plain
text counts them. A full stop, a comma or a closing bracket after an address is not part of it; at most 100.

`spreadsheet_safe(value)` makes plain any text a spreadsheet would run as a formula - one starting with `=` or `@`,
or with `+` or `-` when it is not an amount - by putting a `'` in front, which the sheet hides. Lists and records
are gone through. Use it on what comes from outside before it is written to a sheet.

| Formula | Gives |
|---|---|
| `{{ Index(links_in("Read https://example.com/a."), 1).url }}` | `"https://example.com/a"` |
| `{{ Index(links_in("Read https://example.com/a."), 1).start }}` | `6` |
| `{{ CountRows(links_in("https://a.example and http://b.example/x, both")) }}` | `2` |
| `{{ spreadsheet_safe(["=IMPORTXML(A1)", "-12.50", "Ada"]) }}` | `["'=IMPORTXML(A1)", "-12.50", "Ada"]` |

## Every function

| Kind | Functions |
|---|---|
| Choosing | `If`, `Ifs`, `Switch`, `And`, `Or`, `Not`, `Coalesce` |
| Blanks and kinds | `Blank`, `IsBlank`, `IsEmpty`, `IsMissing`, `IsText`, `IsNumeric`, `IsRecord`, `IsTable`, `Error` |
| Text | `Trim`, `TrimEnds`, `Lower`, `Upper`, `Proper`, `Len`, `LenB`, `Left`, `Right`, `Mid`, `Find`, `Replace`, `Substitute`, `Rept`, `Concat`, `Concatenate`, `Split`, `StartsWith`, `EndsWith`, `Words`, `FirstWords`, `Char`, `UniChar`, `Text`, `Value` |
| Patterns | `IsMatch`, `Match`, `RegexReplace` |
| Numbers | `Round`, `RoundUp`, `RoundDown`, `Trunc`, `Int`, `Abs`, `Sign`, `Mod`, `Power`, `Sqrt`, `Exp`, `Ln`, `Log`, `Pi`, `Min`, `Max`, `Sum`, `Average`, `StdevP`, `VarP`, `Dec2Hex`, `Hex2Dec`, `Rand`, `RandBetween` |
| Angles | `Sin`, `Cos`, `Tan`, `Cot`, `Asin`, `Acos`, `Atan`, `Acot`, `Atan2`, `Degrees`, `Radians` |
| Dates and times | `Now`, `Today`, `Date`, `DateTime`, `Time`, `DateValue`, `DateTimeValue`, `TimeValue`, `DateAdd`, `DateDiff`, `EDate`, `Year`, `Month`, `Day`, `Hour`, `Minute`, `Second`, `Weekday`, `ISOWeekNum`, `IsToday`, `ConvertTimeZone`, `TimeZoneOffset` |
| Lists and tables | `ForAll`, `Filter`, `Lookup`, `Sort`, `SortByColumns`, `Search`, `Distinct`, `GroupBy`, `Ungroup`, `Table`, `Sequence`, `Shuffle`, `First`, `Last`, `FirstN`, `LastN`, `Index`, `Flatten`, `Count`, `CountA`, `CountRows`, `CountIf`, `With`, `Patch`, `AddColumns`, `RenameColumns`, `ShowColumns`, `DropColumns`, `Column`, `ColumnNames` |
| Encodings | `JSON`, `ParseJSON`, `Base64Encode`, `Base64Decode`, `EncodeUrl`, `DecodeUrl`, `HtmlEncode`, `HtmlDecode`, `GUID`, `Compress`, `Decompress`, `CanonicalJSON` |
| Digests and codes | `Hash`, `Md5`, `Hmac`, `RandomText`, `Totp` |
| XML | `ParseXML`, `XPath`, `ToXML` |
| The lower-case names | `format_time`, `parse_time`, `add_time`, `diff_time`, `trunc_time`, `from_unix`, `to_unix`, `contains`, `starts_with`, `ends_with`, `replace`, `substring`, `pad_left`, `pad_right`, `join`, `title`, `fixed`, `ceil`, `floor`, `to_number`, `to_text`, `case`, `regex_match`, `regex_extract`, `regex_replace`, `is_null`, `get`, `pick`, `omit`, `merge`, `keys`, `values`, `unique`, `reverse`, `find` (with a rule), `to_json`, `parse_json`, `canonical_json`, `sha256`, `hmac_sha256`, `uuid`, `url_encode`, `url_decode`, `unaccent`, `similarity`, `edit_distance`, `number_style`, `amounts_in`, `date_order`, `links_in`, `spreadsheet_safe` |

A function that is not there yet is refused by name when the workflow is saved, never while it runs:
*OpenDuct does not have IfError yet*.

Conditions and values that are not text fields - a branch's `when`, a `set` step's values, a loop's `items` - are
written as one formula in braces: `when: "{{ total > 100 }}"`. Without braces, they are
[expressions](expressions.md) in CEL. The templates write every one of them as a formula; many of the apps' own
conditions are still written that way.

## What catches people out

Each of these was run on the order above.

| Formula | Gives |
|---|---|
| `{{ 1 & 2 }}` | `"12"` |
| `{{ "1" + "2" }}` | `3` |
| `{{ IsBlank([]) }}` | `false` |
| `{{ IsEmpty([]) }}` | `true` |
| `{{ IsBlank(Coalesce(customer.phone, "")) }}` | `true` |
| `{{ IsBlank(customer.phone + 1) }}` | `true` |
| `{{ IsBlank(custmer.name) }}` | `true` |
| `{{ ForAll(lines, Value.sku) }}` | `["TOTE", "MUG"]` |
| `{{ ForAll(lines As line, ForAll(lines As other, line.sku & other.sku)) }}` | `[["TOTETOTE", "TOTEMUG"], ["MUGTOTE", "MUGMUG"]]` |
| `{{ value.order }}` | `"A-1042"` |
| `{{ "say " & Char(34) & "hi" & Char(34) }}` | `"say \"hi\""` |
| `{{ Len("a" & Char(10) & "b") }}` | `3` |
| `{{ And(CountRows(lines) = 2, Or(order = "x", customer.country = "CA")) }}` | `true` |
| `{{ ForAll(Sort(lines, price, "desc"), sku) }}` | `["TOTE", "MUG"]` |
| `{{ format_time(add_time(placed, 90, "minutes")) }}` | `"2026-09-14T17:12:10Z"` |
| `{{ format_time(placed, "%A, %B %d") }}` | `"Monday, September 14"` |

- **`&` joins and `+` adds.** `&` writes both sides as text, numbers and lists too. `+` wants numbers: text that is
  a number is taken as one, and any other text fails the step.
- **An empty list is not blank.** `IsBlank` is true for what is not there and for empty text; ask `IsEmpty(list)` or
  `CountRows(list) = 0` of a list. Empty text is blank, so `Coalesce(x, "")` is still blank.
- **A name that is nowhere is blank, not a mistake.** A field's name typed wrongly (`custmer`) gives blank, and a
  blank in arithmetic makes the answer blank: nothing fails. A test run shows what each formula gave.
- **Some names are the run's own**: `value` (the whole record), `message`, `steps`, `trigger`, `links`, `vars`, and
  in a loop `item` and `index`. A field of the record that has one of these names is read through `value`, as
  `value.steps`.
- **`Value` is not `value`.** Inside a list function, `Value` with a capital is the row; `value` is always the run's
  record. Functions' names are in any case; these two names are not.
- **A row's own name lasts as far as its function.** In `ForAll(lines As line, ...)`, `line` means the row inside
  that `ForAll` - and inside a `Filter`, `Concat` or `Sum` written there - and nothing outside it.
- **A quote and a new line in text**: a quote is written twice (`"say ""hi"""`) or as `Char(34)`; a new line is
  `Char(10)`.
- **`And` and `Or` are functions**: `And(a, b)`, never `a And b`.
- **Sorting from the largest** is `Sort(list, by, "desc")`, with the word in quotes.
- **Units of time are written out**: `days`, `hours`, `minutes`, `seconds`, `weeks`, `months`, `quarters` or
  `years`. Another word fails the step, naming these.
- **A weekday's name and AM or PM** are written by `format_time` (`%A`, `%p`); `Text` writes neither.
- **A formula has 100 ms.** One that takes longer is stopped and its step fails, saying so. A list a function makes
  is at most 100,000 items.

## Workflows made before formulas

Workflows already used `{{ }}`, with an expression between the braces instead of a formula. The two can look the same
and answer differently:

| Between the braces | An expression gave | A formula gives |
|---|---|---|
| `a + b`, when they are the texts `1` and `2` | `12` | `3`: `+` adds, and `&` joins |
| `total > 5`, when there is no `total` | nothing | `false` |

So what a file says decides, and nothing is rewritten by itself:

- **A workflow or an app that does not say `format: 2` is read as it always was.** It runs, is shown and is saved as
  it is.
- **To write formulas in it**, convert the file:

  ```sh
  openduct workflow to-formulas workflows/*.yaml           # says what would change
  openduct workflow to-formulas --write workflows/*.yaml   # changes the files
  ```

  Only what is between the braces changes, and `format: 2` is written at the top. Comments, order and layout stay as
  they were. The same command takes an app's `app.yaml`.
- **A file is converted whole, or not at all.** When something in it has no formula yet, the command says which line
  and why, and leaves the file as it was. A condition without braces is an expression either way, and stays.
- **Look at what it says it judged.** A `+` between two values is taken to add numbers (write `&` if it joins text).
  `StartsWith` and `EndsWith` do not mind the letters' case, where the expression did. A workflow may also treat
  something that is missing differently: test it after it is converted.

## What is not there yet

| Not there yet | Use today |
|---|---|
| `IfError`, `IsError`: catching a failure inside a formula | A step's *When it fails*: carry on, then branch on its error |

Every example on this page is run as a test (`crates/openduct-expr/tests/formula_guide.rs`): each formula in a
*Formula | Gives* table, on the page's own sample order, must give the answer written beside it. What a formula covers is what
this page shows; what is in the table above is not there yet.
