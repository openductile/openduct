# Netlify

Sites on [Netlify](https://www.netlify.com): their deploys and builds, started, cancelled, locked and published again, with form submissions, build hooks and environment variables.

Made with `openduct app from-openapi` from Netlify's own API description, <https://github.com/netlify/open-api/blob/513b8d97191108e7159a1cfe28fa40ea169485cc/swagger.yml> (Swagger 2.0, version 2.63.1; the repository's licence is MIT), then finished by hand: the labels and descriptions are our own words, and Start a build is written from the same description's `createSiteBuild` (its query parameters; the zip upload is left out). The vendor's API reference: <https://open-api.netlify.com/>.

## Signing in

- **A personal access token** (`netlify`): made under **User settings > Applications > Personal access tokens** at app.netlify.com; sent as `Authorization: Bearer`.

## Actions

- **List sites** (`list_sites`): The sites the token may see - by name, or only those owned or shared, if given.
- **List my teams** (`list_teams`): The teams the signed-in user belongs to.
- **List environment variables** (`list_env_vars`): The environment variables of a team, or those set on one site of it.
- **Create a site** (`create_site`): Makes a new site, with a name, a domain of its own and build settings if given.
- **List a site's forms** (`list_forms`): The forms Netlify collects for a site.
- **List a site's form submissions** (`list_site_submissions`): Every submission of every form of a site.
- **List a site's build hooks** (`list_build_hooks`): The addresses that start a build of a site when called.
- **List a site's deploys** (`list_deploys`): A site's deploys - of a branch, a state, production or previews if given.
- **List a site's builds** (`list_builds`): A site's builds, each with its deploy and whether it is done.
- **Get a site** (`get_site`): One site - its name, addresses, published deploy and build settings.
- **Add environment variables** (`create_env_vars`): Adds environment variables to a team, or to one site of it, each with its values for the deploy contexts.
- **Create a build hook** (`create_build_hook`): Makes an address that starts a build of one branch of a site when called.
- **Get a deploy** (`get_deploy`): One deploy - its state, address, branch and commit.
- **Update a site** (`update_site`): Changes a site's name, domains, password or build settings.
- **List a form's submissions** (`list_form_submissions`): The submissions of one form.
- **Get a build** (`get_build`): One build - its deploy, commit, whether it is done and its error if it failed.
- **Get a form submission** (`get_submission`): One form submission - who sent it and what each field held.
- **Lock a deploy** (`lock_deploy`): Keeps a deploy published: later deploys are built but not published.
- **Cancel a deploy** (`cancel_deploy`): Stops a deploy that is waiting or building.
- **Unlock a deploy** (`unlock_deploy`): Lets later deploys be published again.
- **Publish an earlier deploy** (`publish_deploy`): Publishes an earlier deploy of a site again.
- **Clear cached content** (`purge_cache`): Clears what Netlify's CDN has cached for a site - all of it, or what carries the cache tags given.
- **Delete a site** (`delete_site`): Removes a site and its deploys.
- **Delete a form submission** (`delete_submission`): Removes one form submission.
- **Start a build** (`trigger_build`): Builds a site from its linked repository now - a branch, a commit or a pull request if given - as soon as the team has room for it.

## Triggers

- **A new form submission** (`new_form_submission`): Each new submission of a site's forms, asked for every few minutes.
- **A deploy ended** (`deploy_finished`): Each deploy of a site that reaches the state chosen - ready by default, or error - asked for every few minutes.

Both ask Netlify's lists and start a run for each item not seen before; the first poll starts from now. Netlify's own outgoing webhooks are signed with a JSON Web Signature, which OpenDuct's webhook triggers do not check yet, so they are not offered.

## Not done

- Signing in at Netlify (the description names OAuth 2.0's implicit flow only).
- Deploying files (zip and file uploads), functions and edge functions.
- The other operations of the description: DNS zones and records, members, snippets, assets, split tests, service instances, deploy keys, notification hooks, dev servers, agent runners, databases.
- Netlify's outgoing webhooks as triggers (signed with a JSON Web Signature).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges made from the API description's schemas (`tests/`), with made-up values: what each request must send, and an answer that fits; a build started; both triggers' polls.

```sh
openduct app check apps/netlify --bar 80
openduct app test apps/netlify
```
