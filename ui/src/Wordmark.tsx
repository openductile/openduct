// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// OpenDuct's name, with its D drawn as the mark: the letter D as a pipe, the flow entering it, in fire red (a lighter
// red on a dark page - styles.css, .wordmark__mark). The other letters take the page's own colour, so the name reads
// in dark and light alike. The mark is as tall as the capitals beside it and stands on their line.

/** The mark's lines, in the 64 by 64 box it is drawn in. */
export const MARK_PIPE = "M6 12 H33 A20 20 0 0 1 33 52 H6";
export const MARK_FLOW = "M6 32 H33";
export const MARK_FLOW_END = "M33 32 h0.01";

export function Wordmark(props: { height?: number }) {
  // The letters are set at this size; the name's box is about as tall as `height` asked for.
  const size = (props.height ?? 56) * 0.6;
  return (
    <span className="wordmark" role="img" aria-label="OpenDuct" style={{ fontSize: size }}>
      <span aria-hidden="true">Open</span>
      {/* Only the mark's own lines are in view (6..58 across, 7..57 down), so it sits against its neighbours. */}
      <svg className="wordmark__mark" viewBox="6 7 52 50" fill="none" strokeWidth="10" aria-hidden="true">
        <path d={MARK_PIPE} strokeLinejoin="round" />
        <path d={MARK_FLOW} />
        <path d={MARK_FLOW_END} strokeLinecap="round" />
      </svg>
      <span aria-hidden="true">uct</span>
    </span>
  );
}
