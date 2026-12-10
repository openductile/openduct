# Your Gmail, sorted and answered by a model on your own machine

Two workflows, each from a template, with an AI model that runs on your own computer in Ollama:

- **Each new email put under a label**: Needs reply, Bills, Newsletters, Notifications or Personal. Newsletters and
  notifications also leave the inbox - archived, never deleted.
- **Ask your own inbox**: a chat page where you ask about your email ("when does my flight leave?") and an AI agent
  searches Gmail, reads the emails that look right, and answers, naming the email it found the answer in. It only
  reads: it cannot send, label or delete anything.

The emails go from Gmail to OpenDuct and from OpenDuct to the model on your machine. No online AI service is asked,
and there is no AI key to pay for.

## What you need

- **Ollama** with a model that answers in JSON and calls tools. This tutorial was run with NVIDIA Nemotron, `nemotron-3.5-bolt:e4b` (7.2 GB), on a
  MacBook Pro with an M2 Pro and 16 GB:

  ```sh
  ollama pull nemotron-3.5-bolt:e4b
  ollama serve
  ```

- **OpenDuct started with `--allow-private-network`.** Workflows reach nothing on this machine's own network unless
  the admin allows it, and Ollama listens on `localhost`:

  ```sh
  openduct start --allow-private-network
  ```

  It lets every workflow of the installation reach this machine's network, not only the model's address
  ([what a workflow may reach](../security.md#what-a-workflow-may-reach)).

- **A Google account**, and your own OAuth client at Google: the Gmail API turned on, its redirect URI the address
  the credential's form shows, and the scope `gmail.modify` beside `gmail.send`, `gmail.readonly` and `gmail.compose`
  ([your app at Google](../../apps/gmail/README.md)). Its Client ID and Client secret go into the credential.
  For your own account, an OAuth consent screen in *Testing* with yourself as a test user will do; Google then
  warns that the app is not verified, because it is yours.

## 1. The model, as a credential

**Credentials → Add a credential → AI model → Ollama, on this machine.** The address is filled in
(`http://localhost:11434/v1`) and no key is asked for. Name it `local_model`, give the model's name
(`nemotron-3.5-bolt:e4b`) and keep it.

A model that thinks before it answers is asked not to, so that a category or a tool call has all of its answer's
room ([AI steps](../ai-steps.md#services)).

## 2. Gmail, as a credential

**Credentials → Add a credential → Gmail**, and choose **Sign in with Google, to sort mail too**: the sorting
workflow moves and labels emails, which the plain sign-in does not allow. Name it `gmail`. The form shows the
redirect address your Google client must list (Copy it there if it is not yet); type in the client's **Client ID**
and **Client secret**, then **Connect**. Google shows what OpenDuct asks for; the credential is sealed when it is kept
and never shown back.

## 3. Each new email put under a label

**Templates →** *Each new email put under a label by a model on this machine* **→ Use this template.**

- It starts with each new email in the inbox, asked for every minute (`q: in:inbox`; any Gmail search narrows it,
  `in:inbox -from:me` or `label:to-sort`, say). The first check notes the mail already there and sorts only what
  arrives after it: switching it to **Live** does not go through years of mail.
- **sort** gives the model who the email is from, its subject and up to 3,000 characters of its text, and asks for
  one category. Each category's description is what the model goes by: change them to say what *your* bills or
  newsletters look like.
- An email the model cannot place is left as it was. For the rest, **settings** says which label each category goes
  under; a label that is not in Gmail yet is made the first time it is needed.
- Newsletters and notifications are archived: their `INBOX` label is taken off. They stay in **All Mail** and under
  their label.

Press **Preview** to see each step on the newest email in your inbox: the model on this machine sorts it, and the
label it would get is shown, not put on. Then switch it from **Draft** to **Live**. Each email that arrives is a run under **Runs**, and a minute or
so later it has its label in Gmail.

## 4. Ask your own inbox

**Templates →** *Ask your own inbox, answered by an agent on this machine* **→ Use this template.**

- Open its trigger and set a **password** of your own: the chat reads your email. Switch it to **Live**; the trigger
  shows the chat page's address.
- The agent has two tools: **search_emails** (Gmail's search, the newest 8 at most) and **read_email** (one email's
  sender, date, subject and text). Its instructions tell it to search with the one word most likely to be in the
  email, to search again with other words when nothing is found, to read the one to three emails most likely to
  hold the answer, and to say when no email says - never to guess.
- Each question is answered on its own, so ask it in full: "when does my flight to Lisbon land?", not "and when
  does it land?". An agent's memory of a conversation needs an installation that keeps run data, which a new one
  does not.

## How well it did

Tried on 2026-12-08 with `nemotron-3.5-bolt:e4b` in Ollama 0.40.21 on the MacBook Pro above, before a Gmail account
was connected:

- **Sorting:** 16 made-up emails sent to the template's sort step, each with the categories a person would accept
  (an invoice that also asks for a document may be Bills or Needs reply). All 16 were put in an accepted category.
  One at a time, an email took 0.8 to 1.0 seconds, the model already loaded.
- **Asking:** the template's agent, with stand-in tools searching 12 made-up emails as Gmail does, asked five
  questions with an answer and one without. With its first instructions - one search, then answer - it found 1 of
  5: a search such as "landlord deposit" finds nothing when no email holds both words, and it said so. Told to start
  with one word and to search again, it answered all 5 and named the email each came from, and it said "not found"
  for the sixth. It never made an answer up. Each answer took 3 to 5 seconds.

A model this size does well at one decision, and at a short search-and-read. When it gets something wrong, change a
category's description, or give the credential a larger model: the workflows stay the same.

## What goes where

- Each email OpenDuct reads goes to the model on this machine and nowhere else. Even so, e-mail addresses, phone
  numbers, card numbers and keys in it are replaced with placeholders before the model sees them; names and the
  rest of the text go as they are ([what a model is sent](../security.md#what-a-model-is-sent)).
- A run keeps what each step did, as every run does; the installation and the workspace decide for how long, or
  that nothing is kept ([keep nothing](../studio/keep-nothing.md)).
- The Gmail credential is sealed in OpenDuct. Removing it in **Credentials**, or OpenDuct's access in your Google
  account, stops both workflows.

## More with the same model

Two more templates use the same `local_model` credential, and no Gmail:

- **Ask your own documents, answered by a model on this machine**: a chat page over a folder of your own papers - a
  lease, an insurance policy, a warranty - that answers in a sentence or two and names the document. It needs a
  second Ollama credential, `local_embeddings`, with an embedding model (`ollama pull nomic-embed-text`), and the
  folder given when OpenDuct starts: `--files-root documents=<your folder>`.
- **Each morning, the top stories summarised by a model on this machine**: at 7:00, the five headlines of Hacker
  News that matter most, and what connects them, written as a Markdown file into `--files-root briefings=<folder>`.

Both were run with `nemotron-3.5-bolt:e4b` in Ollama on the MacBook Pro above on 2026-12-09, on made-up documents
and that morning's news.
