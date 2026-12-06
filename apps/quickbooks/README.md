# QuickBooks Online

Customers, invoices and estimates in [QuickBooks Online](https://quickbooks.intuit.com).

## Registering this installation with Intuit (once, by its admin)

1. At [developer.intuit.com](https://developer.intuit.com), **Dashboard → Create an app → QuickBooks Online and
   Payments**, with the scope `com.intuit.quickbooks.accounting`.
2. In the app's **Keys & credentials**, add the redirect URI shown in OpenDuct under **Settings → App sign-ins**
   (`https://<your studio>/oauth/callback`).
3. Copy the **Client ID** and **Client Secret** into **Settings → App sign-ins → QuickBooks Online**. Use the
   Development keys with a sandbox company; Production keys need Intuit's app assessment.

## Connecting a company

Under Credentials, add a QuickBooks Online credential (or its sandbox one) and **Connect**: sign in at Intuit and
choose the company. OpenDuct keeps the token and the company's id, and renews the token as it runs out.

## Actions

- **Add a customer** (`add_customer`).
- **Make an invoice** (`create_invoice`): its lines in QuickBooks' own form; its date, the address it is sent to and
  a private note when given (added 2026-12-03).
  Its number (`number`, QuickBooks' DocNumber, at most 21 characters) when given - QuickBooks keeps it when
  **Custom transaction numbers** is on in its sales settings, and gives its own next number otherwise (added
  2026-12-04, from Intuit's Invoice schema).
- **Make an estimate** (`create_estimate`): its lines in QuickBooks' own form, with its number, date, the date it
  must be accepted by, its status (`Pending`, `Accepted`, ...), the address it is sent to and a private note; it is
  not emailed (added 2026-12-04, from Intuit's Estimate entity reference).
- **Record a payment received** (`receive_payment`): against one invoice, so it shows as paid, with a reference,
  date, note and the account it went into (added 2026-12-03, from Intuit's Payment entity reference).
- **Find records** (`find`): a QuickBooks query, such as `select * from Invoice where Balance > '0'` or
  `select * from Payment`; what it finds comes under the name of what was asked for (`Invoice`, `Payment`).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges from Intuit's documented requests and answers (`tests/`).

A recorded query of payments was added, and the one of invoices made fuller, on 2026-11-28, with the fields of Intuit's
published schema of the accounting API (`Finance.xsd`, in the data module of Intuit's own QuickBooks V3 SDK at
<https://github.com/intuit>, read that day; Intuit's reference pages need a browser).
