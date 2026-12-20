// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The shapes the public API sends and answers, as JSON Schema (OpenAPI 3.1's own). An answer may carry more than
//! is said here: a program reads what it knows and passes over the rest.

use serde_json::{Value, json};

fn text(about: &str) -> Value {
    json!({ "type": "string", "description": about })
}

fn number(about: &str) -> Value {
    json!({ "type": "integer", "description": about })
}

fn list_of(schema: &str, about: &str) -> Value {
    json!({ "type": "array", "items": { "$ref": format!("#/components/schemas/{schema}") }, "description": about })
}

fn object(about: &str, required: &[&str], properties: Value) -> Value {
    json!({ "type": "object", "description": about, "required": required, "properties": properties })
}

fn reference(schema: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{schema}") })
}

/// Every schema, by name.
#[allow(clippy::too_many_lines)] // one entry a schema
pub(super) fn all() -> Value {
    let when = |about: &str| number(&format!("{about}, in seconds since 1970"));
    // In parts: one json! of them all is past the macro's depth.
    let mut all = json!({
        "Problem": object("Why a request was refused.", &["error"], json!({ "error": text("What is wrong, in words.") })),
        "Answer": { "type": "object", "description": "The answer." },
        "Definition": {
            "type": "object",
            "description": "A workflow as written: its name, trigger and steps (the same as its YAML file, in \
                JSON). See the workflow reference in the docs.",
            "required": ["name", "steps"],
            "properties": {
                "name": text("Its name, unique in the workspace."),
                "format": number("2: values in {{ }} are formulas."),
                "trigger": { "description": "What starts it: manual (when there is none), webhook, a schedule, an app, a topic..." },
                "triggers": { "type": "array", "items": { "type": "object" }, "description": "In place of trigger: \
                    several, each with its own name (name, and one trigger's settings); a run's trigger.name says \
                    which started it." },
                "steps": { "type": "array", "items": { "type": "object" }, "description": "Its steps, in order." },
                "notes": { "type": "array", "items": { "type": "object" }, "description": "Notes on the canvas." },
                "groups": { "type": "array", "items": { "type": "object" }, "description": "Groups on the canvas." },
            },
            "example": { "name": "Big orders", "format": 2, "trigger": "webhook", "steps": [
                { "name": "total", "set": { "amount": "{{ value.qty * value.price }}" } },
                { "name": "tell", "http": { "method": "POST", "url": "https://hooks.example.com/orders",
                    "json": { "text": "Order of {{ steps.total.amount }}" } } }
            ] },
        },
        "DefinitionBody": object("A definition sent.", &["definition"], json!({ "definition": reference("Definition") })),
        "Workflow": object("A workflow.", &["id", "name", "active", "version", "definition"], json!({
            "id": text("Its id."),
            "name": text("Its name."),
            "active": { "type": "boolean", "description": "Whether it is on: started by its trigger." },
            "version": number("Its newest version's number."),
            "definition": reference("Definition"),
            "hook": { "type": ["string", "null"], "description": "Its webhook's path, for a webhook trigger." },
            "form": { "type": ["string", "null"], "description": "Its form's path, for a form trigger." },
            "triggers": { "type": ["array", "null"], "items": { "type": "object" }, "description": "With several \
                triggers: each one's name, kind and address (hook, form or chat), when it has one." },
            "look": { "type": "array", "items": { "type": "string" }, "description": "What to look at before it is on." },
            "created": when("When it was made"),
            "updated": when("When it last changed"),
        })),
        "WorkflowSummary": object("A workflow in a list.", &["id", "name", "active"], json!({
            "id": text("Its id."),
            "name": text("Its name."),
            "active": { "type": "boolean" },
            "version": number("Its newest version's number."),
            "folder": { "type": ["string", "null"], "description": "The id of its folder." },
            "folder_path": { "type": ["string", "null"], "description": "Its folder's path, as Sales / Leads." },
            "tags": { "type": "array", "items": { "type": "string" } },
        })),
        "WorkflowList": object("Workflows.", &["workflows"], json!({
            "workflows": list_of("WorkflowSummary", "The workflows, by name."),
            "role": text("The caller's role in the workspace."),
        })),
        "Active": object("On or off.", &["active"], json!({ "active": { "type": "boolean", "default": true } })),
        "Checked": object("A definition that is right.", &["ok"], json!({
            "ok": { "type": "boolean" }, "trigger": text("Its trigger's kind."), "steps": number("How many steps."),
        })),
        "Deleted": object("What was deleted.", &["deleted"], json!({ "deleted": text("Its id or name.") })),
        "A2aRequest": object("A JSON-RPC 2.0 request of A2A 1.0: SendMessage or GetTask.", &["jsonrpc", "method"], json!({
            "jsonrpc": text("2.0"),
            "id": { "description": "The request's id, given back with its answer." },
            "method": text("SendMessage (params.message: messageId, role, parts of text or data, contextId) or GetTask (params.id)."),
            "params": { "type": "object" },
        })),
        "A2aAnswer": object("A JSON-RPC 2.0 answer: a result ({task}, or a task) or an error ({code, message}).", &["jsonrpc"], json!({
            "jsonrpc": text("2.0"),
            "id": { "description": "The request's id." },
            "result": { "type": "object", "description": "SendMessage: {task}. GetTask: the task - id, contextId, status {state, message, timestamp}, artifacts." },
            "error": { "type": "object", "description": "code and message: -32001 no such task, -32002 not canceled, -32004 not served here, -32005 a file part, -32009 another version." },
        })),
        "AgentCard": object("An A2A 1.0 agent card.", &["name", "supportedInterfaces"], json!({
            "name": text("The workflow's name."),
            "description": text("What it does: its chat trigger's a2a.description, or the workflow's."),
            "version": text("The workflow's version."),
            "supportedInterfaces": { "type": "array", "items": { "type": "object" }, "description": "Its JSON-RPC address, for protocol version 1.0." },
            "skills": { "type": "array", "items": { "type": "object" } },
        })),
        "DraftFromRun": object("The run, and its agent step when more than one agent called tools in it.", &["run"], json!({
            "run": text("The run's id: one that ended well, kept whole."),
            "step": text("The agent step whose calls are made into steps."),
        })),
        "Drafted": object("A workflow made from an agent's run, switched off.", &["workflow", "calls"], json!({
            "workflow": reference("Workflow"),
            "calls": number("How many of the agent's calls became steps."),
            "left_out": { "type": "array", "items": { "type": "string" }, "description": "The calls left out, and why." },
            "from_trigger": { "type": "array", "items": { "type": "string" }, "description": "The arguments that read the trigger's value." },
            "masked": { "type": "object", "additionalProperties": { "type": "integer" }, "description": "How many values of each kind were masked: never a value." },
        })),
    });
    let part0 = json!({
        "Version": object("A version of a workflow.", &["number"], json!({
            "number": number("Its number, from 1."),
            "name": { "type": ["string", "null"], "description": "The name given to it, as Before the price change." },
            "note": { "type": ["string", "null"] },
            "created": when("When it was saved"),
            "by": text("Who saved it."),
        })),
        "VersionList": object("Versions.", &["versions"], json!({ "versions": list_of("Version", "Newest first.") })),
        "VersionName": object("A version's name and note; an empty name takes it away.", &["name"], json!({
            "name": text("At most 80 characters."), "note": text("At most 2,000 characters."),
        })),
        "Compared": object("Two versions compared.", &["from", "to", "compared"], json!({
            "from": { "type": "object" }, "to": { "type": "object" },
            "compared": { "type": "object", "description": "Settings and steps added, removed and changed, and \
                each side's steps in order." },
        })),
        "Restored": object("An older version made the newest.", &["version", "restored"], json!({
            "version": number("The new newest version."), "restored": number("The version restored."),
        })),
        "Uses": { "type": "object", "description": "What a workflow uses (credentials, apps, workflows, \
            variables, topics, tables, files), each with whether it is there; and the workflows using it." },
        "Dependencies": { "type": "object", "description": "The workflows using what was asked about; with \
            nothing asked, what every workflow uses." },
    });
    let part1 = json!({
        "Step": object("What a step of a run did.", &["name"], json!({
            "name": text("The step's name."), "kind": text("Its kind."), "attempts": number("Tries made."),
            "ms": number("Milliseconds it took."), "result": { "description": "What it gave back." },
            "error": { "type": ["string", "null"] },
        })),
        "Run": object("A run.", &["status", "steps"], json!({
            "run": text("Its id."),
            "status": { "type": "string", "enum": ["done", "failed", "skipped", "waiting"] },
            "at": { "type": ["string", "null"], "description": "The step it ended at, if not done." },
            "error": { "type": ["string", "null"] },
            "ms": number("Milliseconds it took."),
            "steps": list_of("Step", "Its steps, in the order they ran."),
            "workflow": { "type": "object", "description": "Its workflow's id and name, in the list of every run." },
        })),
        "RunList": object("Runs.", &["runs"], json!({ "runs": list_of("Run", "Newest first.") })),
        "Input": object("What a run is given.", &[], json!({ "input": { "description": "The run's value." } })),
        "Accepted": object("A run queued.", &["accepted", "run"], json!({
            "accepted": { "type": "boolean" }, "run": text("The id the run will have."),
        })),
        "TestBody": object("A try.", &[], json!({
            "from": {
                "type": "string", "enum": ["newest"],
                "description": "`newest`: the newest item its app trigger finds now, kept nowhere.",
            },
            "input": { "description": "Or the sample input." },
            "trigger": text("With several triggers: the one it starts from, by name (its sample, its newest item, its own \
                trigger.name); none asked for, the first."),
            "definition": reference("Definition"),
        })),
        "PreviewBody": object("A preview.", &[], json!({
            "from": {
                "type": "string", "enum": ["last", "newest"],
                "description": "`last`: the last input it was given; `newest`: the newest item its app trigger finds now, kept nowhere.",
            },
            "input": { "description": "Or a sample input." },
            "trigger": text("With several triggers: the one it starts from, by name (its sample, its newest item, its own \
                trigger.name); none asked for, the first."),
            "definition": reference("Definition"),
        })),
        "TestRun": object("A run that sent nothing.", &["run"], json!({ "run": reference("Run") })),
        "Metrics": object("How its runs went.", &["metrics"], json!({ "metrics": { "type": "object" } })),
        "Shape": object("What is kept of the shape of each step's answer.", &["shape"], json!({ "shape": {
            "type": "object",
            "description": "By step: each path the workflow reads from its answer, with its kind, since when, whether \
                it has settled and whether some run found it missing. Names and kinds, never a value.",
        } })),
        "AcceptShape": object("The step whose new answer is accepted; none: every step's.", &[], json!({
            "step": text("The step's name."),
        })),
        "Sheet": object("A workflow's handover sheet.", &["markdown", "version"], json!({
            "markdown": text("The sheet, as Markdown: definitions and counts, never a value from a run."),
            "version": { "type": "integer", "description": "The version it was made from." },
        })),
    });
    let part2 = json!({
        "Failed": object("Failed runs.", &["failed"], json!({ "failed": { "type": "array", "items": object(
            "A failed run.", &[], json!({
                "run": text("Its id."), "error": text("Why."), "event": { "description": "Its input." },
                "error_kind": {
                    "type": "string", "enum": ["not_sent", "answered", "may_have_arrived", "failed"],
                    "description": "What its failed step's request came to: never sent, answered, sent and perhaps \
                                    arrived though no answer settled it, or no request of its own.",
                },
                "may_send_twice": {
                    "type": "boolean",
                    "description": "Its failed step's request changes something and may have arrived: running it \
                                    again may do that twice.",
                },
            })
        ) } })),
        "Queued": object("Failed runs queued again.", &["queued"], json!({
            "queued": number("How many."),
            "from": { "type": "string", "enum": ["failed_step", "start"], "description": "Where each runs again from." },
        })),
        "RunAgain": object("Where each failed run runs again from.", &[], json!({
            "from": {
                "type": "string", "enum": ["failed_step", "start"], "default": "failed_step",
                "description": "failed_step: the steps that had ended are taken as the run's history kept them, and the \
                                step that failed sends the same key; start: every step runs again, with new keys.",
            },
            "confirm_may_send_twice": {
                "type": "boolean", "default": false,
                "description": "Run them again though some failed at a step whose request may have arrived (their \
                                may_send_twice): that request may be done twice. Without it, such records are not \
                                run again and the answer is 409.",
            },
        })),
        "Waiting": object("Runs waiting.", &["waiting"], json!({ "waiting": { "type": "array", "items": object(
            "A run waiting.", &["run", "step", "kind"], json!({
                "run": text("Its id."), "step": text("The step waiting."), "kind": text("form, approval or time."),
                "until": { "type": ["integer", "null"] }, "url": { "type": ["string", "null"], "description": "Its page." },
            })
        ) } })),
        "File": { "type": "string", "format": "binary", "description": "The file." },
        "LinkList": object("File links that still work.", &["on", "links"], json!({
            "on": { "type": "boolean", "description": "Whether the installation's admin turned file links on." },
            "links": { "type": "array", "items": object("A file link: never its address.", &["id", "expires_at"], json!({
                "id": text("Its id."), "workflow": text("The workflow whose run made it."), "step": text("Its step."),
                "name": text("The file's name."), "type": text("The file's media type."), "size": number("Its bytes."),
                "made": text("When it was made (ISO 8601)."), "expires_at": text("When it stops working (ISO 8601)."),
                "downloads": { "type": ["integer", "null"], "description": "How many it allows; null: as many as asked for." },
                "downloads_left": { "type": ["integer", "null"] },
            })) },
        })),
        "Revoked": object("A link revoked.", &["id", "revoked"], json!({
            "id": text("Its id."), "revoked": { "type": "boolean" },
        })),
        "Credential": object("A credential: never its values.", &["name", "kind"], json!({
            "name": text("Its name."),
            "kind": text("Its kind, as smtp or slack_bot."),
            "fields": { "type": "array", "items": { "type": "string" }, "description": "The names of its fields." },
            "tags": { "type": "array", "items": { "type": "string" } },
            "updated": when("When it last changed"),
        })),
        "CredentialList": object("Credentials.", &["credentials"], json!({
            "credentials": list_of("Credential", "By name."),
        })),
        "Variables": object("Variables, all of them.", &["values"], json!({
            "values": { "type": "object", "additionalProperties": { "type": "string" }, "example": { "region": "eu-west" } },
        })),
    });
    let part3 = json!({
        "Folder": object("A folder.", &["id", "name"], json!({
            "id": text("Its id."), "name": text("Its name."),
            "parent": { "type": ["string", "null"], "description": "The folder it is in." },
            "path": text("Its path, as Sales / Leads."), "depth": number("1 at the top."),
        })),
        "NewFolder": object("A folder's name and the folder it is in.", &[], json!({
            "name": text("1 to 80 characters."),
            "parent": { "type": ["string", "null"], "description": "Its parent's id; null for the top." },
        })),
        "FolderDeleted": object("A folder deleted.", &["deleted"], json!({
            "deleted": text("Its id."), "moved_up": { "type": "object" }, "to": { "type": ["string", "null"] },
        })),
        "Organised": object("Folders and tags.", &["folders", "tags"], json!({
            "folders": list_of("Folder", "By path."),
            "tags": { "type": "array", "items": object("A tag.", &["tag"], json!({
                "tag": text("The tag."), "workflows": number("Workflows with it."), "credentials": number("Credentials with it."),
            })) },
            "limits": { "type": "object" },
        })),
        "FolderOf": object("The folder to move to.", &["folder"], json!({
            "folder": { "type": ["string", "null"], "description": "Its id; null for none." },
        })),
        "Tags": object("Tags: all of them.", &["tags"], json!({
            "tags": { "type": "array", "items": { "type": "string" }, "maxItems": 20, "example": ["billing", "eu"] },
        })),
        "Place": object("Where a workflow or credential is.", &["kind", "item"], json!({
            "kind": text("workflow or credential."), "item": text("Its id or name."),
            "folder": { "type": ["string", "null"] }, "tags": { "type": "array", "items": { "type": "string" } },
        })),
        "TagName": object("A tag's new name.", &["name"], json!({ "name": text("1 to 40 characters.") })),
        "EmbedAsk": object("A frame asked for.", &["email", "site"], json!({
            "email": text("The member to sign in."),
            "site": text("The site that frames it, as the workspace names it: https://portal.example.com."),
            "open": text("The studio's page to open: / unless said, as /workflows/{id}."),
            "role": { "type": "string", "enum": ["viewer", "editor", "admin"], "description": "At most this role." },
        })),
        "EmbedCode": object("A one-time address for the frame.", &["url", "expires_in"], json!({
            "url": text("The address to frame, on the studio: used once."),
            "expires_in": number("Seconds it is good for."),
            "role": text("The role the frame has."),
        })),
        "Retagged": object("A tag renamed or taken off.", &["tag", "changed"], json!({
            "tag": text("The tag."), "renamed_to": { "type": ["string", "null"] }, "changed": number("How many changed."),
        })),
    });
    merge(&mut all, part0);
    merge(&mut all, part1);
    merge(&mut all, part2);
    merge(&mut all, part3);
    all
}

fn merge(into: &mut Value, more: Value) {
    if let (Some(into), Value::Object(more)) = (into.as_object_mut(), more) {
        into.extend(more);
    }
}
