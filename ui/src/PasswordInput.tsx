// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A password a person types for an account - the first account's, their own at sign-in, a new one, a first one for
// someone added: hidden as it is typed, with a button beside it that shows it and hides it again. It stays a password
// field to the browser (its `autoComplete` says which kind), so a password manager still finds it and fills it, and
// a shown password is not spell-checked. Every such field is this one. A credential's secret is not: it is written,
// and never shown back.

import { useId, useState, type InputHTMLAttributes, type ReactNode } from "react";
import { Sym } from "./Sym";
import "./PasswordInput.css";

type Props = Omit<InputHTMLAttributes<HTMLInputElement>, "type" | "autoComplete"> & {
  /** `new-password` where one is made, `current-password` where one is asked for. */
  autoComplete: "new-password" | "current-password";
  /** What the field asks for, above it. Without it, the field is named by its `aria-label`. */
  label?: ReactNode;
  /** The password as the button names it: "password", unless the form asks for more than one. */
  what?: string;
};

export function PasswordInput({ label, what = "password", id, ...input }: Props) {
  const made = useId();
  const field = id ?? made;
  const [shown, setShown] = useState(false);
  const control = (
    <span className="password-input">
      <input {...input} id={field} type={shown ? "text" : "password"} spellCheck={false} autoCapitalize="none" autoCorrect="off" />
      <button
        type="button"
        className="tg-icon password-toggle"
        aria-controls={field}
        aria-label={`${shown ? "Hide" : "Show"} ${what}`}
        title={shown ? "Hide" : "Show"}
        onClick={() => setShown(!shown)}
      >
        <Sym name={shown ? "hide" : "eye"} />
      </button>
    </span>
  );
  if (label === undefined) return control;
  return (
    <div className="password-field">
      <label htmlFor={field}>{label}</label>
      {control}
    </div>
  );
}
