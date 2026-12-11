# Why OpenDuct exists

A company's data is the most valuable thing it has, and AI makes it more valuable. OpenDuct was built so a
company can put AI to work on its own data, on its own machines, without handing that data to anyone.

Five decisions follow from that.

## 1. Your data stays yours

OpenDuct runs where the data already is: a laptop, a server, a small device. Events, passwords, and what an AI
agent remembers are kept on your disk. You decide how long they are kept and when they are deleted. Every run is
on record, including each thing a model was asked and what it answered.

## 2. You choose the model

No model is built in. A model is a setting: any AI service, or a model running on your own computer. Change the
setting and the workflow uses the new one. Different steps can use different models.

## 3. Nothing is lost

Every event is written to disk before anything is done with it. If the machine stops halfway, the run goes on
from the step that was going when it comes back: the steps that had ended are not done again
([runs](studio/runs.md#a-run-cut-short-and-run-again)). Events about the same thing stay in order. A run that fails keeps its record, to be run
again once the cause is fixed.

## 4. Written in Rust: safe, fast, small

- **Safe.** Rust checks how memory is used before the program is built, which rules out a whole class of security
  bugs. OpenDuct forbids `unsafe` code in every part of it.
- **Fast.** It runs as native code with no garbage collector, so there are no pauses. A workflow answers in about
  10 milliseconds, and the broker is listening about 12 milliseconds after it starts.
- **Small.** One program, with nothing else to install. It idles in about 21 MiB of memory with the studio, and
  10.5 MiB as a broker alone. The same program fits a server and a device.

The numbers are from a laptop; how each was measured is in the [README](../README.md#how-fast-and-how-small).

## 5. Open source

OpenDuct's own code in this repository is open source under the Apache License 2.0: the broker, the studio, the
apps, the AI steps, clustering and storage. The third-party code kept beside it (`vendor/`) is under its own
open-source licence. The program built from it asks for no licence key, and nothing in it is limited by a
plan or a payment: its bounds are technical ones - sizes, counts and times, each a setting or written down.

---

OpenDuct is new and does not do everything yet. [What it does, and what it does not do yet](capabilities.md) is
kept as a list.
