const COLORS = ["#6fd0c0", "#f0a07c", "#9cc4f5", "#e6cf6b", "#d5a6ef", "#f59db4", "#b9c0c7", "#a3d977"];

export const digitsOf = (tag: string) => [...tag.replaceAll("-", "")].map((digit) => parseInt(digit, 16));

/** The colour that goes with an account's pattern. */
export const colorOf = (tag: string) => COLORS[digitsOf(tag)[15]! % COLORS.length];
