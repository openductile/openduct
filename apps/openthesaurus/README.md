# OpenThesaurus

German synonyms from [OpenThesaurus](https://www.openthesaurus.de), the free German thesaurus: the groups of words
that mean the same, words spelled alike, words that hold or start with some letters, and a word's base form - for
copy that varies its words, a search that also finds the synonyms, or a hint when a word is mistyped.

Written by hand, in our own words, from OpenThesaurus's [API page](https://www.openthesaurus.de/about/api) (read
2026-11-28; the page names no licence for its text). The page shows the request and its options but not the answer;
the answer's field names are those OpenThesaurus's own source gives
(<https://github.com/danielnaber/openthesaurus> at commit daa70ad73007,
`grails-app/controllers/openthesaurus/SynsetController.groovy`; AGPL-3.0 - read for the names only, nothing copied).
There is no OpenAPI description.

## Signing in

- **A contact** (`openthesaurus`): no account and no key. OpenThesaurus asks that every request names, in its
  User-Agent, a way to reach whoever sends it (a web or email address); the credential holds that.

OpenThesaurus's terms, from the same page: the API is free; it expects a link to www.openthesaurus.de where its data
is shown (a note in the imprint is enough when the data is only used behind the scenes); more than 60 requests a
minute from one address are refused; anyone who plans to use it for long should write to it first; and bulk work
should use its [database download](https://www.openthesaurus.de/about/download), not the API.

## Actions

- **Find synonyms** (`find_synonyms`, the default): each group of words that mean the same as the word (`terms`, a
  word's `level` saying its register when it has one), with the group's `categories`; the broader and narrower terms
  too if asked.
- **Look up a word in full** (`look_up_word`): the whole answer - the groups and, as asked, `similarterms`,
  `substringterms`, `startswithterms` and `baseforms`.
- **Suggest words spelled alike** (`suggest_spelling`): up to five known words, the closest first, each with its
  `distance` (how many letters differ).
- **Find words that hold some letters** (`find_words_containing`) and **Find words that start with some letters**
  (`find_words_starting_with`): 10 unless asked, up to 250, from a place in the list.
- **Get a word's base form** (`get_base_form`): `baseforms`, empty when the word is one already or is not known.

None changes anything, so a preview runs it for real. A word OpenThesaurus does not know gives nothing, not a
failure. Umlauts are searched as their plain letters (tur also finds Tür), as the page says.

## Not done

- The answer as XML, and `mode=all` (the page says it is for trying out only).
- OpenThesaurus's search of Wikipedia and Wiktionary, which its API does not offer.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the API page and the source's field names, with made-up answers (`tests/`): every
action, groups with their broader terms, a word that is not known, and too many requests refused (429) in the words
OpenThesaurus's source gives.

```sh
openduct app check apps/openthesaurus --bar 80
openduct app test apps/openthesaurus
```
