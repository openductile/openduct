# Discourse

Topics, posts, categories, users and groups of a [Discourse](https://www.discourse.org) forum: topics started and answered, personal messages sent, posts found and edited, users added, invited and put in groups.

Made by `openduct app from-openapi` from Discourse's API description, <https://docs.discourse.org/openapi.json> (OpenAPI 3.1; github.com/discourse/discourse_api_docs at `1580709f521af4ce2c30b5df4881ee6997a62b2e`, MIT), fetched on 2026-11-28, then finished by hand. The vendor's API reference: <https://docs.discourse.org/>. The webhook's signature is as Discourse's guide says (<https://meta.discourse.org/t/49045>).

## Signing in

- **An API key and the user it acts as** (`discourse`): in the forum's admin pages, under **API keys**, a new key (for all users, or one). Give the forum's address, the key and the user name it acts as (`system`, or a user's); they go in the `Api-Key` and `Api-Username` headers. What the key may do is what that user may: the admin actions need an admin.

## Good to know

- A new topic and a reply are both *posts* in Discourse: **Start a topic** gives the first post, with the topic's id in `topic_id`.
- Discourse has rules of its own for a post (a title of 15 letters, a body of 20, by default): a refusal says which.
- The lists read one page (30 topics, or the newest posts).

## Actions

- **Start a topic** (`create_topic`): A new topic in a category, with its first post; the text may be Markdown.
- **Reply in a topic** (`reply`): A new post in a topic - to the topic, or to one of its posts.
- **Send a personal message** (`send_private_message`): A personal message to one user or several, by their user names.
- **Look up a post** (`get_post`): One post, by id, with its text.
- **Edit a post** (`update_post`): Changes a post's text, with a reason if given.
- **Delete a post** (`delete_post`): Removes a post.
- **List the latest posts** (`list_posts`): The newest posts of the whole forum, the newest first: one page.
- **Like or flag a post** (`like_post`): Likes a post (action type 2) or raises a flag on it (the other types).
- **List the latest topics** (`list_topics`): The topics last written in (or, if asked, last made), the newest first: one page.
- **Look up a topic** (`get_topic`): One topic, by id, with its first posts.
- **Change a topic** (`update_topic`): Changes a topic's title or moves it to another category.
- **Delete a topic** (`delete_topic`): Removes a topic.
- **Close, pin or hide a topic** (`set_topic_status`): Turns a status of a topic on or off: closed, pinned, pinned everywhere, archived or visible.
- **Invite someone to a topic** (`invite_to_topic`): Invites a user (by user name) or a person (by email) to a topic.
- **Search** (`search`): Topics, posts and users that fit words or a search such as @ann category:support.
- **List categories** (`list_categories`): The categories, with their ids and slugs.
- **List a category's topics** (`list_category_topics`): A category's topics, the last written in first: one page.
- **Add a category** (`create_category`): A new category, with its colours.
- **Look up a user by user name** (`get_user`): One user, by user name: name, trust level, groups and what the profile shows.
- **Look up a user by id** (`admin_get_user`): One user, by id, as an admin sees it.
- **List users** (`list_users`): The users, as an admin sees them: one page of 100.
- **Add a user** (`create_user`): A new user account, active at once if asked.
- **List groups** (`list_groups`): The groups, with their ids.
- **Add users to a group** (`add_group_members`): Puts users in a group, by their user names.
- **Invite someone to the forum** (`create_invite`): An invitation by email (or a link to pass on), to a topic or groups if named.

## Triggers

- **A new topic** (`new_topic`): Each topic started on the forum, the newest asked for every few minutes.
- **A new post** (`new_post`): Each post written on the forum - a new topic's first post or a reply - the newest asked for every few minutes.
- **A post made or edited (as the forum says so)** (`post_event`): Each post event the forum's webhook sends - made, edited, deleted - checked by its signature.

**A new topic** and **A new post** ask the forum every 5 minutes and run what was not seen before (the first poll runs nothing). **A post made or edited** takes the forum's own webhook, each delivery checked by its signature (HMAC-SHA256 of the body with the webhook's secret).

## Not done

- More pages of the lists of topics, and of search.
- File uploads, backups, badges, tags and tag groups, notifications, site settings, suspending and silencing users.
- Registering the webhook: it is made in the forum's admin pages (the trigger says how), with a secret of your own.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges (`tests/`): what each request must send, and an answer that fits it, made from the vendor's API reference. Most answers are made from the API description's schemas.

Triggers are tested with recorded exchanges and deliveries (`tests/trigger_*.yaml`), any signature made as Discourse documents it.

```sh
openduct app check apps/discourse --bar 80
openduct app test apps/discourse
```
