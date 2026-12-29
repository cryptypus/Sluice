import { signer } from "../lib/words";
import type { Signature } from "../types/Signature";
import { Labelled } from "./icons";

/** Who signed a file. Only a checked result has a mark, and "not signed" is no warning. */
export function Signer({ of }: { of: Signature }) {
  const text = signer(of);
  if (of.kind === "valid") return <Labelled icon="signed">{text}</Labelled>;
  if (of.kind === "invalid") return <Labelled icon="problem">{text}</Labelled>;
  return <span className="text-quiet">{text}</span>;
}
