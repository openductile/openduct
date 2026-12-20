// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The forms of the model steps that are not a conversation: transcribe (a recording's words), make_image (pictures
// from a description), speak (a text read aloud) and make_video (a video from a description). Each names its own
// model, since the credential's is one to talk to; what each service does is said where it is refused.

import type { Step } from "./api";
import { Area, CredentialPicker, Expr, ModelPicker, Text } from "./Steps";

type Fields = Record<string, unknown>;
type Put = (name: string, value: unknown) => void;

export const MAKE_KINDS = ["transcribe", "make_image", "speak", "make_video"];

/** Their entries in the list of steps one may add. */
export const MAKE_KIND_LIST = [
  { kind: "transcribe", label: "Transcribe audio", hint: "A recording's words as text, with their times if asked" },
  { kind: "make_image", label: "Make a picture", hint: "Pictures from a description, each a file of the run" },
  { kind: "speak", label: "Read a text aloud", hint: "A text spoken by a model's voice, as an audio file" },
  { kind: "make_video", label: "Make a video", hint: "A video from a description and a picture, as a file (Gemini, xAI)" },
];

export const VIDEO_RATIOS = ["16:9", "9:16", "1:1", "4:3", "3:4", "3:2", "2:3", "21:9", "5:2"];
export const VIDEO_RESOLUTIONS = ["360p", "480p", "720p", "1080p", "4k"];

export const SPOKEN_FORMATS = ["mp3", "wav", "opus", "aac", "flac", "pcm"];

/** A new step of one of them. */
export function freshMake(kind: string, name: string): Step {
  switch (kind) {
    case "transcribe":
      return { name, transcribe: { credential: "", model: "", file: "{{ value.recording }}" } };
    case "make_image":
      return { name, make_image: { credential: "", model: "", prompt: "A watercolour of {{ value.product }}" } };
    case "make_video":
      return { name, make_video: { credential: "", model: "", prompt: "A slow turn of {{ value.product }} on a stand" } };
    default:
      return { name, speak: { credential: "", model: "", voice: "", text: "{{ value.text }}" } };
  }
}

export function MakeBody({ kind, fields, set }: { kind: string; fields: Fields; set: Put }) {
  const text = (name: string) => String(fields[name] ?? "");
  const optional = (name: string) => (v: string) => set(name, v.trim() ? v : undefined);
  return (
    <>
      <div className="row top">
        <CredentialPicker kind="ai" value={text("credential")} onChange={(v) => set("credential", v)} />
        <ModelPicker credential={text("credential")} value={text("model")} onChange={(v) => set("model", v)} />
      </div>
      {kind === "transcribe" && (
        <>
          <Expr label="Recording" value={text("file")} onChange={(v) => set("file", v)} />
          <div className="row">
            <Text label="Language (optional)" value={text("language")} onChange={optional("language")} placeholder="en" />
            <label className="narrow">
              Timestamps
              <select value={text("timestamps")} onChange={(e) => set("timestamps", e.target.value || undefined)}>
                <option value="">none</option>
                <option value="segments">by segment</option>
                <option value="words">by word</option>
              </select>
            </label>
          </div>
          <Text label="Words and names it may hear (optional)" value={text("prompt")} onChange={optional("prompt")} wide />
          <p className="hint">Its words are steps.&lt;this step&gt;.text; with timestamps, its segments or words too.</p>
        </>
      )}
      {kind === "make_image" && (
        <>
          <Area label="Description" hint="what the picture shows, with formulas in {{ }}" value={text("prompt")} onChange={(v) => set("prompt", v)} />
          <div className="row">
            <Text label="Size (optional)" value={text("size")} onChange={optional("size")} placeholder="1024x1024" />
            <Text label="Quality (optional)" value={text("quality")} onChange={optional("quality")} />
            <label className="narrow">
              Pictures
              <input type="number" min={1} max={4} value={String(fields.count ?? 1)} onChange={(e) => set("count", Number(e.target.value) > 1 ? Number(e.target.value) : undefined)} />
            </label>
            <Text label="File name (optional)" value={text("name")} onChange={optional("name")} placeholder="picture" />
          </div>
          <p className="hint">Each picture is a file of the run: steps.&lt;this step&gt;.file, or .files for several.</p>
        </>
      )}
      {kind === "make_video" && (
        <>
          <Area label="Description" hint="what the video shows and what is heard, with formulas in {{ }}" value={text("prompt")} onChange={(v) => set("prompt", v)} />
          <div className="row">
            <Expr label="First frame (optional)" value={text("image")} onChange={optional("image")} />
            <Expr label="Last frame (optional)" value={text("last_image")} onChange={optional("last_image")} />
          </div>
          <div className="row">
            <label className="narrow">
              Shape
              <select value={text("aspect_ratio")} onChange={(e) => set("aspect_ratio", e.target.value || undefined)}>
                <option value="">the service's own</option>
                {VIDEO_RATIOS.map((r) => (
                  <option key={r} value={r}>
                    {r}
                  </option>
                ))}
              </select>
            </label>
            <label className="narrow">
              Resolution
              <select value={text("resolution")} onChange={(e) => set("resolution", e.target.value || undefined)}>
                <option value="">the service's own</option>
                {VIDEO_RESOLUTIONS.map((r) => (
                  <option key={r} value={r}>
                    {r}
                  </option>
                ))}
              </select>
            </label>
            <label className="narrow">
              Seconds
              <input type="number" min={1} max={15} value={fields.duration === undefined ? "" : String(fields.duration)} onChange={(e) => set("duration", e.target.value ? Number(e.target.value) : undefined)} />
            </label>
            <label className="narrow">
              Sound
              <select value={fields.audio === false ? "false" : ""} onChange={(e) => set("audio", e.target.value === "false" ? false : undefined)}>
                <option value="">with sound</option>
                <option value="false">silent (xAI)</option>
              </select>
            </label>
          </div>
          <div className="row">
            <Text label="File name (optional)" value={text("name")} onChange={optional("name")} placeholder="video" />
            <Text label="Wait at most (optional)" value={text("timeout")} onChange={optional("timeout")} placeholder="10m" />
          </div>
          <p className="hint">Google Gemini (Gemini Omni Flash) and xAI (Grok Imagine) make videos. It takes minutes: the run waits, then the video is a file of the run: steps.&lt;this step&gt;.file.</p>
        </>
      )}
      {kind === "speak" && (
        <>
          <Area label="Text" hint="what to say, at most 10,000 characters" value={text("text")} onChange={(v) => set("text", v)} />
          <div className="row">
            <Text label="Voice" value={text("voice")} onChange={optional("voice")} />
            <label className="narrow">
              Format
              <select value={text("format")} onChange={(e) => set("format", e.target.value || undefined)}>
                <option value="">mp3 (or the service's own)</option>
                {SPOKEN_FORMATS.map((f) => (
                  <option key={f} value={f}>
                    {f}
                  </option>
                ))}
              </select>
            </label>
            <Text label="File name (optional)" value={text("name")} onChange={optional("name")} placeholder="speech" />
          </div>
          <Text label="How to say it (optional)" value={text("instructions")} onChange={optional("instructions")} wide />
          <p className="hint">The audio is a file of the run: steps.&lt;this step&gt;.file.</p>
        </>
      )}
    </>
  );
}
