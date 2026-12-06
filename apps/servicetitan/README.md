# ServiceTitan

Jobs, appointments, technicians' assignments, customers, invoices and pricebook materials in
[ServiceTitan](https://www.servicetitan.com), and notes on jobs - for texts when a technician is on the way, review
requests after a job, the day's numbers and the parts to reorder.

## Source

Written by hand from ServiceTitan's API descriptions at <https://developer.servicetitan.io/apis/> - Job Planning and
Management v2 (jobs, appointments, job notes), Dispatch v2 (appointment assignments), CRM v2 (customers and their
contacts, locations), Accounting v2 (invoices), Pricebook v2 (materials) and Memberships v2 (recurring service events
and memberships), read 2026-12-04 - with their sign-in (OAuth 2.0 client credentials at
`https://auth.servicetitan.io/connect/token`, and the `ST-App-Key` header), and ServiceTitan's guide to the API
developer portal. Labels and descriptions are our own words.

## Signing in

1. In the developer portal (<https://developer.servicetitan.io>), create an app with read access to Jobs,
   Appointments, Job Notes (write, to add notes), Appointment Assignments, Customers, Locations and Memberships - and
   Invoices and Pricebook Materials for the parts used on jobs - and add your tenant. Copy the **App Key** (the app's
   **Keys → Application Key**).
2. In ServiceTitan, **Manage API Application Access**: connect the app, copy the **Client ID** and the **Tenant ID**
   from its details, and **Generate** a **Client Secret**.
3. Add a ServiceTitan credential with the four. OpenDuct trades the client ID and secret for a token at
   ServiceTitan's token address when it needs one, and sends it with the app key on every request; the tenant ID is
   part of each address.

## Actions

- **List jobs** (`list_jobs`): of one status or priority (Low, Normal, High, Urgent), created, completed or changed
  between two times (UTC), or one customer's; every page.
- **Look up a job** (`get_job`).
- **List invoices** (`list_invoices`): one job's, or those dated or changed between two times (UTC), each with its
  items (`type` Service, Material or Equipment, `skuId`, `skuName`, `quantity`, `cost`, `price`); every page. Needs
  read access to Accounting Invoices (added 2026-12-04, from the Accounting v2 API description).
- **List pricebook materials** (`list_materials`): by their IDs (up to 50) or by words, each with its code, name,
  cost, unit and `primaryVendor` (`vendorName`, `vendorPart`, `cost`); every page. Needs read access to Pricebook
  Materials (added 2026-12-04, from the Pricebook v2 API description).
- **Add a note to a job** (`add_job_note`): pinned to the top if asked.
- **List appointments** (`list_appointments`): of one status, one job's, or starting or changed between two times -
  each with its arrival window.
- **List technicians' assignments** (`list_assignments`): who is on which appointment, with the technician's name.
- **Look up a location** (`get_location`): where a job's work is - its address, with latitude and longitude when
  ServiceTitan knows them.
- **List maintenance plan visits** (`list_plan_visits`): the visits members' plans promise (recurring service
  events) - of one follow-up status (`NotAttempted`, `Unreachable`, `Contacted`, `Won`, `Dismissed`), one location's,
  or changed since a time - with each one's date, service, membership and the job booked for it (blank when none);
  every page, up to 5,000. ServiceTitan's list has no date filter: pick the dates in the workflow.
- **Look up a membership** (`get_membership`): its customer and location, status, whether active, its dates.
- **Look up a customer** (`get_customer`) and **List a customer's contacts** (`list_customer_contacts`): their phone
  numbers and emails, and whether a number has opted out of texts (`phoneSettings.doNotText`).

## Triggers

ServiceTitan's APIs send no webhooks for these, so they are asked every few minutes:

- **A technician dispatched** (`appointment_dispatched`): each appointment that turns Dispatched (looked for among
  those changed in the last 12 hours), once.
- **A job booked** (`new_job`): each job created (looked for among those created in the last day), of one priority
  if given - Urgent, for emergencies - once.
- **A job completed** (`job_completed`): each job completed (looked for among those completed in the last two days),
  once.

## Not done

- Booking and changing jobs and appointments, estimates, changing invoices, payments, changing the pricebook, and
  reports; selling, changing or marking memberships and their visits.
- ServiceTitan's integration environment (`api-integration.servicetitan.io`): the app reaches production.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): made-up values in the shape ServiceTitan's API descriptions
give.

```sh
openduct app check apps/servicetitan --bar 80
openduct app test apps/servicetitan
```
