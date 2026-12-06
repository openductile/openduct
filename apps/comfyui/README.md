# ComfyUI

Your own [ComfyUI](https://www.comfy.org), the node-based image (and video) generator: a saved workflow run with your
prompt and seed, its finished images found and downloaded, the queue and the machine's GPUs checked. Prompts and
images stay on your machine.

## Source

Written by hand from ComfyUI's server routes page
(<https://docs.comfy.org/development/comfyui-server/comms_routes>, read 2026-12-04) and the server it describes
(`server.py` and `execution.py` in the ComfyUI repository, read the same day). Labels and descriptions are our own
words.

## Signing in

Enter ComfyUI's address (port 8188 by default). ComfyUI itself asks for no sign-in; when a proxy in front of it asks
for a user name and password, choose **ComfyUI's address behind a password**. Keep ComfyUI off the public internet.

## Actions

- **Run a workflow** (`queue_prompt`): a workflow in ComfyUI's API format - in ComfyUI, **Workflow → Export (API)** -
  with your prompt and seed in it; gives its `prompt_id` and place in the queue. A workflow ComfyUI will not run (a
  missing model, a wrong value) is refused with the node and the reason.
- **Get a run's images** (`get_images`): `done`, `status` (`success`, `error`, or `running` while it is not done) and
  the `images` its first save node wrote (`filename`, `subfolder`, `type`); previews are left out.
- **Download an image** (`download_image`): one of them, as a file for the next steps.
- **Check the queue** (`get_queue`): how many runs are working and waiting, with their prompt ids.
- **Check the machine** (`system_stats`): ComfyUI's version, the system, free memory and each GPU's video memory (in
  GB).
- **Stop the current run** (`interrupt`).

A run takes from seconds to minutes: a workflow queues it, waits, then asks **Get a run's images** until `done`.

## Triggers

None: ComfyUI tells of finished runs over its websocket only.

## Not done

- Uploading input images and masks, the models and node lists, clearing the history, and ComfyUI's cloud service.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a workflow queued, a finished run
with two images (a preview left out), a run not finished, an image downloaded, the queue, the machine behind a password,
a run stopped, and a workflow with a missing model refused.

```sh
openduct app check apps/comfyui --bar 80
openduct app test apps/comfyui
```
