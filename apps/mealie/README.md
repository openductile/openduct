# Mealie

Your own [Mealie](https://mealie.io) recipe manager: a recipe with its ingredients, recipes added from a web page,
the household's meal plan, and a run each time someone sends a recipe from its menu.

## Source

Written by hand from Mealie's documentation (<https://docs.mealie.io>, read 2026-12-04): API usage (tokens,
pagination, meal plan ordering), Features (Recipe Actions: a `post` action sends the recipe's JSON to an address), and
its OpenAPI description (`/openapi.json` on the demo site) for the paths and fields. Households came with Mealie v2.
Labels and descriptions are our own words.

## Signing in

**Your Mealie's address and an API token**: in Mealie, your profile → **API Tokens** (`/user/profile/api-tokens`),
sent as a bearer token. For the trigger, add an **action token**: any long random text you choose.

## Actions

- **Get a recipe** (`get_recipe`): by slug - servings, yield, times, description, `recipeIngredient` (each with
  `quantity`, `unit.name` and `unit.abbreviation`, `food.name`, `note`, and `display`, the line as Mealie shows it),
  steps, tags and categories.
- **Add a recipe from a web page** (`add_recipe_from_url`): Mealie reads the page and adds the recipe; gives its
  `slug`.
- **List the meal plan** (`list_meal_plans`): entries between two dates in date order - `date`, `entryType`
  (`breakfast`, `lunch`, `dinner`, `side`, `snack`, `drink`, `dessert`), and `recipe` (`name`, `slug`) or a `title`
  and `text` for a note - every page.
- **Today's meals** (`todays_meals`): today's entries.

## Triggers

- **A recipe sent from its menu** (`recipe_sent`): Mealie's **Recipe Actions** of type `post` send the recipe's JSON
  when someone picks them in a recipe's menu. In the household's settings, under **Recipe Actions**, add one: type
  `post`, a title people will see (such as "Shopping list"), and the workflow's address followed by `?token=` and
  the credential's action token. Mealie sends `{action, content, recipe_scale}`; the run gets the recipe
  (`content`), its fields named as Mealie's code writes them, in snake_case (`recipe_ingredient`,
  `recipe_servings`). Mealie signs nothing; a delivery without the token is refused. To be sure of what the recipe
  holds, and to have it in the same names as **Get a recipe** gives, read it again by its `slug`.

## Not done

- Shopping lists, cookbooks, foods and units, changing recipes, and household webhooks (their body is not
  documented).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a recipe, one added from a page, a
week's dinners, today's meals, an address that is not a link, and a recipe action sent with and without the token.

```sh
openduct app check apps/mealie --bar 80
openduct app test apps/mealie
```
