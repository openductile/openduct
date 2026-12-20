# E-invoices

An e-invoice is an invoice as structured data: XML a program reads without guessing, after the European standard
EN 16931. It arrives as an XML file (XRechnung, Peppol BIS Billing), or inside a PDF that also shows it as a page
(Factur-X, ZUGFeRD). The **Read an e-invoice** step (`read_einvoice`) reads either into one shape - number, dates,
seller, buyer, lines, VAT, totals, payment - and checks it.

```yaml
- name: invoice
  read_einvoice: { file: '{{ First(steps.mail.attachments) }}' }
- name: summary
  set:
    supplier: '{{ steps.invoice.invoice.seller.name }}'
    number: '{{ steps.invoice.invoice.number }}'
    due: '{{ steps.invoice.invoice.totals.due }}'
    pay_by: '{{ steps.invoice.invoice.due_date }}'
    iban: '{{ First(steps.invoice.invoice.payment.accounts).iban }}'
    checked: '{{ steps.invoice.valid }}'
```

| Setting | What it is |
|---|---|
| `file` | The e-invoice: an XML file, a PDF that carries one, or XML text - a mail's attachment, an upload, a file a step downloaded. The step's settings may be this alone: `read_einvoice: '{{ value.file }}'` |
| `strict` | `true`: a problem the checks find, or a file with no e-invoice, fails the step, its error naming the first five problems. Off by default: problems are reported, and the run goes on |
| `attachments` | The documents the invoice carries (a timesheet, a delivery note, as Base64 inside it) become files of the run, each `.file` of its document. On unless `false` |

## What it reads

| Syntax | Documents | Specifications and profiles named |
|---|---|---|
| UBL 2.1 | `Invoice`, `CreditNote` (also inside a Peppol envelope, `StandardBusinessDocument`) | XRechnung (any version, and its extension), Peppol BIS Billing 3.0 and Self-Billing 3.0, NLCIUS, any other specification of EN 16931 by its identifier |
| UN/CEFACT Cross Industry Invoice (D16B, the version EN 16931 names) | `CrossIndustryInvoice` | XRechnung; Factur-X and ZUGFeRD 2 profiles MINIMUM, BASIC WL, BASIC, EN 16931, EXTENDED, XRECHNUNG; France's EXTENDED-CTC-FR |

The step says which: `syntax` (`UBL` or `CII`), `document`, `specification` (`XRechnung 3.0`, `Peppol BIS Billing 3.0`,
`Factur-X / ZUGFeRD`, `EN 16931`...), `profile`, and the identifiers as written - `customization_id` (BT-24) and
`business_process` (BT-23).

**From a PDF:** the files a PDF carries - those its catalog names as associated files (`/AF`) and its embedded files -
are read. A file named as Factur-X, ZUGFeRD and XRechnung name it - `factur-x.xml`, `xrechnung.xml`,
`zugferd-invoice.xml`, `ZUGFeRD-invoice.xml`, in any case - is taken first; then any other XML file that is an
e-invoice. The result says which file it was (`embedded_file`), how the PDF relates it (`relationship`: `Data`,
`Source`, `Alternative`), and every file the PDF carries (`pdf_files`). A PDF with no e-invoice is not an error:
`found` is `false` and `reason` says so, so the workflow can read the PDF another way - its text with *Extract from a
file*, its fields with a model. A protected (encrypted) PDF, or a damaged one, fails the step.

**Not read:** ZUGFeRD 1.0 (`CrossIndustryDocument`, before EN 16931) - `found: false` says so; an XML signature is
neither checked nor needed; XML that is not an invoice (an order, a despatch advice) is `found: false`.

## The result

`found`, `reason` (when not found), `syntax`, `document`, `specification`, `profile`, `customization_id`,
`business_process`, `from` (`xml`, `pdf` or `file`), `embedded_file`, `relationship`, `pdf_files`, `invoice`, `valid`,
`problems`, and `xml` - the XML as it came, up to 1 MiB (larger, it is left out: keep the file itself). Every field is
there whether found or not, empty when it has nothing.

`invoice` follows EN 16931's semantic model, each field named in plain words. Amounts are numbers, dates
`YYYY-MM-DD`, codes as written with their plain name beside them where a list names them. A field the invoice does not
have is empty (`null`, or `[]` for a list).

| Field | Business term |
|---|---|
| `number` | BT-1 Invoice number |
| `type` | `invoice` or `credit note`, from BT-3 |
| `type_code`, `type_name` | BT-3 Invoice type code (UNTDID 1001: `380` commercial invoice, `381` credit note...) |
| `issue_date`, `due_date` | BT-2, BT-9 |
| `tax_point_date`, `tax_point_code` | BT-7, BT-8 |
| `currency`, `tax_currency` | BT-5, BT-6 |
| `buyer_reference` | BT-10 Buyer reference - in Germany, the Leitweg-ID |
| `project_reference`, `contract_reference`, `order_reference`, `sales_order_reference` | BT-11, BT-12, BT-13, BT-14 |
| `receiving_advice_reference`, `despatch_advice_reference`, `tender_reference` | BT-15, BT-16, BT-17 |
| `object_reference` (`id`, `scheme`), `buyer_accounting_reference` | BT-18, BT-19 |
| `preceding_invoices` (`number`, `issue_date`) | BG-3: BT-25, BT-26 - the invoice a credit note corrects |
| `period` (`start`, `end`) | BG-14: BT-73, BT-74 |
| `seller`, `buyer` | BG-4, BG-7 |
| `.name`, `.trading_name` | BT-27, BT-28 / BT-44, BT-45 |
| `.ids` (`id`, `scheme`), `.legal_id` | BT-29, BT-30 / BT-46, BT-47 |
| `.vat_id`, `.tax_id`, `.legal_info` | BT-31, BT-32, BT-33 / BT-48 |
| `.electronic_address` (`id`, `scheme`) | BT-34 / BT-49 |
| `.address` (`lines`, `city`, `postal_code`, `subdivision`, `country`) | BG-5 / BG-8: BT-35 to BT-40, BT-162 / BT-50 to BT-55, BT-163 |
| `.contact` (`name`, `phone`, `email`) | BG-6 / BG-9: BT-41 to BT-43 / BT-56 to BT-58 |
| `payee` (`name`, `id`, `legal_id`) | BG-10: BT-59 to BT-61 |
| `tax_representative` (`name`, `vat_id`, `address`) | BG-11: BT-62, BT-63, BG-12 |
| `delivery` (`name`, `location`, `date`, `address`) | BG-13: BT-70, BT-71, BT-72, BG-15 |
| `payment.means_code`, `.means`, `.means_text` | BT-81 (UNTDID 4461: `30` credit transfer, `58` SEPA credit transfer, `59` SEPA direct debit...), its name, BT-82 |
| `payment.reference` | BT-83 Remittance information - what to write on the transfer |
| `payment.accounts` (`iban`, `name`, `bic`) | BG-17: BT-84, BT-85, BT-86 |
| `payment.card` (`number`, `holder`) | BG-18: BT-87, BT-88 |
| `payment.direct_debit` (`reference`, `creditor_id`, `debited_account`) | BG-19: BT-89, BT-90, BT-91 |
| `payment.terms` | BT-20 Payment terms |
| `allowances`, `charges` (`amount`, `base`, `percent`, `vat_category`, `vat_rate`, `reason`, `reason_code`) | BG-20: BT-92 to BT-98 / BG-21: BT-99 to BT-105 |
| `totals.lines`, `.allowances`, `.charges` | BT-106, BT-107, BT-108 |
| `totals.without_vat`, `.vat`, `.vat_in_tax_currency`, `.with_vat` | BT-109, BT-110, BT-111, BT-112 |
| `totals.prepaid`, `.rounding`, `.due` | BT-113, BT-114, BT-115 Amount due for payment |
| `vat_breakdown` (`category`, `rate`, `taxable`, `amount`, `exemption_reason`, `exemption_code`) | BG-23: BT-118, BT-119, BT-116, BT-117, BT-120, BT-121 |
| `notes` (`subject`, `text`) | BG-1: BT-21, BT-22 |
| `documents` (`id`, `description`, `url`, `name`, `media_type`, `file`) | BG-24: BT-122 to BT-125 - `file` is the attached document as a file of the run |
| `lines` | BG-25 |
| `.id`, `.note`, `.object_id` | BT-126, BT-127, BT-128 |
| `.quantity`, `.unit_code`, `.unit` | BT-129, BT-130 and its plain name (UN/ECE Recommendation 20: `H87` piece, `HUR` hour, `KGM` kilogram; Recommendation 21's packages: `XBX` box) |
| `.net_amount`, `.order_line`, `.accounting_reference` | BT-131, BT-132, BT-133 |
| `.period` (`start`, `end`) | BG-26: BT-134, BT-135 |
| `.allowances`, `.charges` (`amount`, `base`, `percent`, `reason`, `reason_code`) | BG-27: BT-136 to BT-140 / BG-28: BT-141 to BT-145 |
| `.net_price`, `.price_discount`, `.gross_price`, `.price_quantity`, `.price_unit_code` | BT-146 to BT-150 |
| `.vat_category`, `.vat_rate` | BT-151, BT-152 |
| `.name`, `.description` | BT-153, BT-154 |
| `.seller_item_id`, `.buyer_item_id`, `.standard_item_id` (`id`, `scheme`), `.classifications` | BT-155, BT-156, BT-157, BT-158 |
| `.origin_country`, `.attributes` (`name`, `value`) | BT-159, BG-32: BT-160, BT-161 |

VAT categories (BT-118, BT-151) are written as their codes: `S` standard rate, `Z` zero rated, `E` exempt, `AE`
reverse charge, `K` intra-community supply, `G` export outside the EU, `O` outside the scope of VAT, `L` and `M` the
Canary Islands' and Ceuta and Melilla's taxes.

## The checks

Each problem is `{rule, field, message}`: the rule it breaks, by the name EN 16931 (or XRechnung, or Peppol) gives it,
the business term it is about, and what is wrong in words - `{rule: BR-CO-15, field: BT-112, message: "the total with
VAT is 120.00 but the total without VAT plus the VAT is 119.00"}`. `valid` is `true` when there is none.

**These are not a full validation.** EN 16931, XRechnung and Peppol publish their rules as Schematron, with XML
schemas beside them; the step does not run those. It checks the rules below - the ones that decide whether an invoice
can be booked and paid as it stands - and says by name which one a problem breaks. An invoice the step finds no
problem in may still be refused by a validator that runs every rule; to prove an invoice valid, run the official
validator.

| Checked | Rules |
|---|---|
| Fields every invoice has | BR-01 to BR-16 (specification, number, issue date, type, currency, seller's and buyer's name, address and country, the totals, at least one line); BR-CO-25 (an amount due says when: a due date or terms); BR-CO-26 (the seller is identified); BR-CO-03; BR-52; BR-53; BR-55; BR-62 and BR-63 (an electronic address says its scheme); BR-64, BR-65 |
| Each line | BR-21 to BR-28 (identifier, quantity, unit, net amount, item name, net price, no negative price); BR-CO-04 (a VAT category); BR-41 to BR-44 (a line's allowances and charges); Peppol's R120: quantity times price, with the line's allowances and charges, is the line's net amount, within 0.02 |
| Allowances and charges | BR-31 to BR-33, BR-36 to BR-38 (amount, VAT category, reason) |
| The totals add up | BR-CO-10 to BR-CO-16, each to the cent |
| VAT | BR-CO-18 (a VAT breakdown); BR-45 to BR-48; for each category: BR-x-01 (the breakdown has each category used), BR-x-02 (the VAT ids it asks for), BR-x-05 (the lines' rates: positive for S, zero for Z, E, AE, K, G), BR-x-08 (each breakdown's taxable amount is what its lines, allowances and charges come to), BR-x-09 (no VAT where there is none), BR-x-10 (a reason for no VAT: E, AE, K, G, O; none for S and Z); BR-CO-17 (each breakdown's VAT is its taxable amount times its rate, within 1.00) |
| Payment | BR-49, BR-50, BR-61 (a credit transfer names the account to pay into); every IBAN's check digits (rule `iban`, ISO 13616) |
| Codes | BR-CL-01 (invoice type), BR-CL-03 and BR-CL-04 (ISO 4217 currencies), BR-CL-14 (ISO 3166-1 countries), BR-CL-16 (payment means), BR-CL-17 and BR-CL-18 (VAT categories), BR-CL-23 (UN/ECE Recommendation 20 and 21 units; a unit the list has deleted is a problem too), BR-CL-24 (the media types an attached document may be); BR-CO-09 (a VAT id starts with its country); BR-DEC (amounts with at most two decimals); rules `number` and `date` (a number or a date that is not one) |
| XRechnung | BR-DE-1 to BR-DE-9 (payment instructions, the seller's contact with name, phone and e-mail, both cities and postal codes), BR-DE-15 (the Leitweg-ID, BT-10) |
| Peppol BIS Billing 3.0 | R001 (business process), R003 (a buyer reference or an order reference), R010 and R020 (both electronic addresses) |
| Factur-X MINIMUM and BASIC WL | Rule `profile`: these profiles are summaries, with no lines and not every field EN 16931 asks for. The line and VAT breakdown rules are not checked on them |

**Not checked:** the XML schemas (an element in the wrong place or one the syntax does not have is not found); the
other code lists (allowance and charge reasons, electronic address schemes, item classification schemes, VAT
exemption reasons); the rules of the national specifications other than XRechnung's listed above (none of France's,
Italy's, Belgium's or the Netherlands' own); the rules that compare an invoice with another document; the rules for
the Canary Islands' (`L`) and Ceuta and Melilla's (`M`) categories beyond their codes; signatures.

## Safety

The XML is read by a reader written for e-invoices, which refuses what an e-invoice has no need of:

- **No DTD, no entities of its own, nothing fetched.** An e-invoice has no `<!DOCTYPE>`; one fails the step
  (`refused: a DTD`), so no external entity (XXE) and no entity expansion ("billion laughs") is ever read. Only XML's
  own five entities and character references are. Nothing is fetched from the network: a schema location, a URL in an
  attached document's reference, is text.
- **Limits:** 10 MiB of XML, 64 elements deep, 200,000 elements, 64 attributes on one element - over any, the step
  fails with `refused:`. The run's own file limits apply first (10 MiB a file).
- **PDFs:** read by the studio's own PDF reader; an encrypted PDF is refused; at most 200,000 objects, 64 MiB unpacked
  from all of its streams, 50 attached files, an attached file at most 10 MiB; the whole read stops after 60 seconds.
- **Attached documents** become files of the run only as Base64 inside the invoice says they are; they are not opened.
  They count against the run's files (20 a run, 32 MiB in all); one that does not fit is a problem, not a failure.

## Checking an invoice read by a model

Most invoices are not e-invoices: they are PDFs and pictures, read by a model or by OCR. What comes back looks
right and may not be. The **Check an invoice** step (`invoice_check`) takes the record that was read and checks it
by rules - no model, no file - and says by name which rule an invoice fails.

```yaml
- name: read
  extract:
    credential: model
    text: '{{ steps.pdf.text }}'
    sources: true
    schema: { ... }                          # supplier, number, date, due, currency, subtotal, tax_lines, total, lines
- name: checked
  invoice_check:
    invoice: '{{ steps.read.json }}'
    text: '{{ steps.pdf.text }}'             # the document's text
    sources: '{{ steps.read.sources }}'      # from extract with sources: true
    calculated: '{{ steps.read.calculated }}'
    own_companies: ['DE123456789', 'Acme GmbH']
    supplier_currencies: '{{ steps.settings.currencies }}'   # { supplier's name or tax id: currency }
    file: '{{ steps.pdf_file }}'             # for file_hash
- where: '{{ steps.checked.ok }}'            # the rest go to a person, with steps.checked.problems
```

**The record** (`invoice`): `supplier`, `supplier_tax_id`, `number`, `date`, `due`, `currency`, `subtotal`,
`total`, `lines` (each `description`, `qty`, `rate`, `amount`, and `tax_rate` when lines carry their own),
`tax_lines` (each `rate`, `base`, `amount`) - or, with one tax, `tax` and `tax_rate`. Amounts are numbers; a rate is
in per cent (`19` for 19%). A field left out is not checked.

**The result:** `ok`; `problems`, each `{rule, field, message}`; `notes`, in plain words; `document_type`
(`invoice` or `credit_note`); `currency` (the code decided on, or empty); `style` and `date_order` (how the text
writes numbers and dates, when it settles them); `date` and `due` as `2026-04-03`; `key`; `file_hash`.

| Rule | The trap it catches |
|---|---|
| `line_math` | A line whose quantity times its rate is not its amount, to the cent. A row a model "recovered" counts only by its own sum |
| `line_blank` | A line whose amount is not in the text, by the `sources` given: a blank the model filled in, or a row made up to fit a gap |
| `lines_sum` | The lines do not come to the subtotal |
| `tax_lines` | A tax amount that is not its rate of its base. Each tax line is checked on its own, so an invoice with two rates is not held to one |
| `total_sum` | The subtotal and the tax lines do not come to the total |
| `not_zero`, `has_lines` | All zeros add up (0 + 0 = 0): the total and the subtotal must not be 0, and there is at least one line |
| `in_text` | An amount that is not among the numbers the document writes, read the way it writes them. A model that reads `1.250,00` as 1.25 on the price, the line and the total alike keeps every sum in balance: this is the rule that sees it |
| `credit_note` | A negative total, a negative line, or the words credit note, credit memo, Gutschrift, avoir, nota di credito, nota de crédito, creditnota in the text. It goes to a person with `document_type: credit_note`; a sign is never changed to make a sum pass |
| `currency` | No currency, or a sign that is several currencies' (`$`, `¥`, `kr`, `R`, `Rs`, `Fr`) with no known currency for the supplier - or a code that is not the supplier's known one: USD and CAD with the same amounts both add up |
| `own_company` | The supplier's tax id or name is one of `own_companies`: the buyer was taken for the supplier |
| `dates` | Due before the invoice's date; or a date written in numbers that is one day with the day first and another with the month first, when neither the text nor `date_order` settles it |
| `missing`, `not_a_number` | No supplier or number; an amount that is not a number (read it first: `value(text, style)`) |

- **Notes, not problems:** a tax given as a rate only is worked out and said ("tax calculated from rate: 7.5% of
  200 is 15"); a field named in `calculated` is not looked for in the text; a line with no quantity and rate is
  taken as given, and said so.
- **Rounding** (`rounding`): tax rounded line by line and tax rounded on the sum can differ by a cent or two.
  `either` (the default) takes both; `per_total` only the tax of the base rounded once; `per_line` the lines' taxes
  each rounded, worked out exactly when every line gives its `tax_rate`, otherwise within half a cent a line.
  Everything else is to the cent, unless `tolerance` says how far a sum may be off.
- **Currency signs that name one currency:** € £ ₹ ₩ ₽ ₺ ₪ ₫ ฿ ₴ ₦ ₱ zł Kč, and `US$`, `C$`, `A$`, `NZ$`, `HK$`,
  `S$`, `R$`.

**Duplicates.** `key` is the supplier and the number together - the supplier's tax id or, without one, its name in
lower case without its legal form (GmbH, AG, Ltd, LLC, Inc, S.A., SARL, S.r.l., S.p.A., B.V., Pvt Ltd and the like,
at the end of the name), then the number without spaces, its leading zeros kept: `acmelager|00417`. Look it up in
your table before keeping an invoice. The number alone is wrong both ways: two suppliers use the same number, and
dropping the second as a duplicate loses an invoice. `file_hash` is the hash of the file's bytes: the same PDF
sent twice has the same one, however differently a model read it the second time.

## E-invoices and the law

E-invoicing between businesses is becoming a duty in several countries. As official sources said on 2026-12-13:

- **Germany:** every business must be able to receive e-invoices from 1 January 2025; issuing them becomes a duty
  over a transition up to 31 December 2026, or up to 31 December 2027 for a business with a turnover of up to
  EUR 800,000 in the year before ([Federal Ministry of Finance, FAQ](https://www.bundesfinanzministerium.de/Content/DE/FAQ/e-rechnung.html)).
- **Belgium:** structured e-invoices between Belgian VAT-registered businesses from 1 January 2026, by Peppol
  ([einvoice.belgium.be](https://einvoice.belgium.be/en/article/structured-electronic-invoices-between-companies-are-compulsory-2026)).
- **France:** every business must be able to receive e-invoices from 1 September 2026, through an approved platform;
  large and mid-sized businesses issue them from 1 September 2026, small and micro businesses from 1 September 2027
  ([impots.gouv.fr](https://www.impots.gouv.fr/actualite/facturation-electronique)).

Rules change; check the official source for your case. Reading an e-invoice is not the same as receiving it the way a
law asks: in France, through an approved platform; in Belgium, through Peppol.

## Templates

Templates that read e-invoices: e-invoices from a mailbox booked as bills in Xero; a supplier told, politely and
precisely, what is wrong with an e-invoice; a ledger of e-invoices in a Google Sheet with the originals in Google
Drive and a monthly file for the accountant; e-invoice lines matched with purchase orders; a weekly list of what to
pay - the templates whose names start with `finance-e-invoice`.
