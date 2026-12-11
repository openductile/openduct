# Your first workflow: an order form to HubSpot and Slack

A customer fills in your order form on Typeform. You want them in HubSpot as a contact, and your team told in Slack,
without copying anything by hand. This tutorial builds that workflow in the studio in about fifteen minutes, and
tries it on a real answer before anything is changed.

You need OpenDuct, a HubSpot account and a Slack workspace. The form can be Typeform or any other form tool
([forms](forms.md) shows several).

## 1. Start OpenDuct and make your account

```sh
openduct start --data-dir ./data
```

Open the address it prints (`http://127.0.0.1:5480`). The first visit makes the owner's account:

![The welcome page: your name, e-mail address and a password](../images/tutorials/01-welcome.png)

## 2. Add the two credentials

A credential holds what a step needs to reach a service. It is sealed when it is kept, and never shown back.

- **HubSpot**: in HubSpot, **Settings → Integrations → Private Apps → Create a private app**, with the scopes
  `crm.objects.contacts.read` and `crm.objects.contacts.write`. Copy its access token.
- **Slack**: in Slack, add an **Incoming Webhook** to the channel the team reads, and copy its address.

In the studio, **Credentials → Add a credential**, choose the kind, give it a name your steps will use, and paste the
token or address:

![Add a credential: the kinds to choose from](../images/tutorials/03-credential-kinds.png)

Here they are called `shop-hubspot` and `team-slack`:

![The credentials page: each one's name and kind, never its secret](../images/tutorials/02-credentials.png)

## 3. Make the workflow and choose its trigger

**New workflow**, and name it. Click **Starts when** and choose **Webhook**: the form will call the workflow's
address each time it is answered. Give it a token, so only your form can.

![The webhook trigger: its address, its token, and a curl command to try it](../images/tutorials/05-trigger-webhook.png)

The address is the workflow's own, made at random. The token can go in a header, as a bearer token, or as
`?token=` on the address - the last is what a form tool takes. [Triggers](triggers.md) covers the other ways a
workflow can start: among them the studio's own **Form** ([forms](../studio/forms.md)), and Typeform's app trigger,
which adds its webhook to the form when the workflow goes Live ([app triggers](../studio/triggers.md#app-triggers)).

## 4. Connect the form and send one real answer

**Preview** and **Run** try a workflow on what its trigger really gives - for a webhook, the last call it had - so
the form comes first.

In Typeform, **Connect → Webhooks → Add a webhook**, and paste the workflow's address with `?token=` and its token
added. The studio must be reachable from the internet for that - behind HTTPS (a proxy, or the studio's own:
[the studio over HTTPS](../security.md#the-studio-over-https)), with `--studio-host` naming it: see
[deployment](../deployment.md).

Switch the workflow from **Draft** to **Live**, and answer your form once (or press Typeform's **Send test request**):
the call appears under **Runs** at once. Switch it back to **Draft** while you build - that answer stays the one
Preview and Run use until another comes.

## 5. Pick the answers out

Typeform sends the answers as a list, each with the `ref` you gave its question. Add a **Set fields** step called
`answers`, with one field for each answer you need:

| Field | Formula |
|---|---|
| `name` | `{{ Lookup(value.form_response.answers, field.ref = "name").text }}` |
| `email` | `{{ Lookup(value.form_response.answers, field.ref = "email").email }}` |
| `product` | `{{ Lookup(value.form_response.answers, field.ref = "product").choice.label }}` |

The step's window shows its **Input** on the left - the answer, field by field, once you have pressed **Preview** -
its settings in the middle, and its **Output** on the right. Click a field on the left to put it into the box you
are writing in.

![The Set fields step: the answer's fields, the three formulas, and what they gave](../images/tutorials/08-step-set-fields.png)

## 6. Add the contact to HubSpot

Click **+** under the step, search for the app, and choose it:

![Add a step: search the steps and apps](../images/tutorials/11-add-step.png)

Choose **HubSpot**, the credential `shop-hubspot`, and the action **Add a contact**. Its inputs come from the app's
own definition: put `{{ steps.answers.email }}` in Email and `{{ steps.answers.name }}` in First name - or click
`email` and `name` under `steps.answers` on the left.

![The HubSpot step: credential, action and inputs, beside its input and output](../images/tutorials/09-step-hubspot.png)

## 7. Tell the team in Slack

Add a **Slack** step with the credential `team-slack`, and a message:

```text
New order from {{ steps.answers.name }} ({{ steps.answers.email }}): {{ steps.answers.product }}
```

![The Slack step: the message with values from the earlier step](../images/tutorials/10-step-slack.png)

## 8. Preview it, then run it

Press **Preview**. The whole workflow runs on that answer: what it reads is read for real, and **nothing is
changed** - each app step shows the request it would make, with the credential's secret as `•••`. Each step is marked
done, failed, or not reached:

![The canvas after a preview: every step done](../images/tutorials/07-tested.png)

Click a step to see what it gave. When the requests look right, **Run** makes them: the contact is added, the team
told. Then **Save**, and switch the workflow to **Live**.

## 9. Watch it run

- **Runs** shows each answer's run, step by step, with what each step gave.
- If HubSpot or Slack refuses or does not answer, the step is tried again (set under *When it fails*), then the
  answer is kept in **CatchErr**, to run again once the cause is fixed. Nothing is lost.
- Several answers run at once - up to 10 unless you choose otherwise, under the trigger's *Runs at once*.

## The workflow as a file

The studio keeps the workflow as YAML; `openduct workflow check` and `openduct workflow test` read the same file.

```yaml
format: 2
name: Order form to HubSpot and Slack
trigger:
  webhook: { token: your-own-token }
steps:
  - name: answers
    set:
      name: '{{ Lookup(value.form_response.answers, field.ref = "name").text }}'
      email: '{{ Lookup(value.form_response.answers, field.ref = "email").email }}'
      product: '{{ Lookup(value.form_response.answers, field.ref = "product").choice.label }}'
  - name: contact
    hubspot: { action: create_contact, credential: shop-hubspot, email: '{{ steps.answers.email }}', firstname: '{{ steps.answers.name }}' }
  - name: tell_team
    slack: { credential: team-slack, text: 'New order from {{ steps.answers.name }} ({{ steps.answers.email }}): {{ steps.answers.product }}' }
```

Next: [the other triggers](triggers.md), [other forms](forms.md), and [building an app](build-an-app.md) for a
service OpenDuct does not have yet.
