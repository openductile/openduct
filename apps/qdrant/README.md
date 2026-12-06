# Qdrant

The collections of your own [Qdrant](https://qdrant.tech), or a Qdrant Cloud cluster: listed, looked up and removed;
every point of one read with its payload; aliases listed and moved from one collection to another. Adding passages
and searching them is the **Vector store** step's (`store: qdrant`); this app is for looking after the collections
themselves - such as rebuilding one with a new embedding model and moving searches over to it.

Written by hand from Qdrant's API reference, <https://api.qdrant.tech/api-reference> (version 1.20, read
2026-12-03).

## Signing in

- **Qdrant's address and an API key** (`qdrant`): the address, such as `https://qdrant.example.com:6333` (a Qdrant
  Cloud cluster's endpoint, or your own), and an API key if the Qdrant asks for one, sent as `api-key`. It is the
  same credential a Qdrant vector store step signs in with: one serves both.

## Good to know

- **An alias** is another name for a collection. Searches that name the alias go to whichever collection it names
  now, so moving it moves them all at once - and moving it back undoes that.
- **Read every point** reads 500 points a page, up to 50,000 a run, each with its payload: for a collection a Vector
  store step made, that is the passage's `text`, `source`, `position` and `metadata`.

## Actions

- **List collections** (`list_collections`): Every collection's name.
- **Look up a collection** (`get_collection`): A collection's status, how many points it holds (about), and its vectors' size and distance.
- **Read every point of a collection** (`read_points`): Each point's id and payload - without its vector unless asked - 500 a page, up to 50,000; only those a filter keeps, when given.
- **Delete a collection** (`delete_collection`): Removes a collection and every point in it; result is false when there was none.
- **List aliases** (`list_aliases`): Every alias, with the collection it names.
- **Point an alias at a collection** (`move_alias`): Makes an alias name the collection given, in one request: taken off the collection it named before, if any, and put on this one.

## Tested

Not run against a live account; tested against recorded exchanges.

```sh
openduct app check apps/qdrant
openduct app test apps/qdrant
```
