# FMCSA

US trucking and bus companies registered with the Federal Motor Carrier Safety Administration, from its Company
Census File on the Department of Transportation's open-data site
(<https://data.transportation.gov/d/az4n-8mr2>): carriers by state, fleet size, kind of operation and USDOT number -
for a list of active fleets of a size in a state.

## Signing in

- **No token, or a free app token** (`fmcsa`): without a token, requests share a small allowance with everyone else
  who sends none, and are often answered "Too many requests". An app token is free: sign up at
  <https://data.transportation.gov>, then **Developer Settings**, **Create New App Token**. It is sent as
  `X-App-Token`; with none, nothing is sent.

## Actions

- **Search carriers** (`list_carriers`, the default): by state, power units (trucks, tractors and buses), status,
  kind of operation, hazardous materials, the day added, or words of the name; `where` adds conditions in the site's
  own query words. The latest registered first, 500 a page, up to four pages. Fields keep the file's own names
  (`legal_name`, `dba_name`, `phy_city`, `power_units`, `total_drivers`, `add_date`...); numbers and dates come as
  text (`power_units: "34"`, `add_date: "20260914"`).
- **Get a carrier** (`get_carrier`): one by its USDOT number.
- **Count carriers** (`count_carriers`): how many active carriers a state has within a range of power units.

Every action only reads, so a preview runs it for real.

**People.** The file names up to two company officers and gives a phone number and an e-mail address, as carriers
filed them. They are in the step's result; keep them out of what a model reads.

## Source

Facts (the dataset, its columns and their values) from the Company Census File's own description on
<https://data.transportation.gov> (read 2026-12-06), and the query parameters from the site's query documentation
(<https://dev.socrata.com/docs/queries/>), written in our own words. The file is published by FMCSA
from its registration system and marked public.

## Not done

- **FMCSA's QCMobile API** (a carrier's safety scores, operating authority and insurance, by USDOT or docket number;
  it needs a free WebKey): its documentation pages at <https://mobile.fmcsa.dot.gov/QCDevsite/docs/> refused to be
  read when this was written, so nothing was built from memory. To add once the pages and a WebKey are at hand.
- No trigger: a workflow on a schedule with an `only_new` step does the same.
- The other files of the site: inspections, crashes, insurance and authority history.

## Tested

Not run against a live account; tested against recorded exchanges. The recorded exchanges (`tests/`) use made-up carriers and people.
The live site answered "Too many requests" to every query sent without an app token on 2026-12-06, so none was run
there. The columns and their values were read from the dataset's own description.

```sh
openduct app check apps/fmcsa --bar 80
openduct app test apps/fmcsa
```
