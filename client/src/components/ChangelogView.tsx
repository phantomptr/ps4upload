import type { Block, Inline } from "../lib/changelog";

/** CHANGELOG.md's blocks (lib/changelog.ts), as written: the changelog is in English. */
export function ChangelogView({ blocks }: { blocks: Block[] }) {
  return (
    <div className="flex flex-col gap-2 text-sm" dir="ltr">
      {blocks.map((b, i) =>
        b.kind === "heading" ? (
          <h3 key={i} className="mt-2 text-sm font-semibold first:mt-0">
            {b.text}
          </h3>
        ) : b.kind === "list" ? (
          <ul key={i} className="flex list-disc flex-col gap-1.5 ps-5">
            {b.items.map((item, j) => (
              <li key={j}>
                <InlineText parts={item} />
              </li>
            ))}
          </ul>
        ) : (
          <p key={i}>
            <InlineText parts={b.text} />
          </p>
        ),
      )}
    </div>
  );
}

function InlineText({ parts }: { parts: Inline[] }) {
  return (
    <>
      {parts.map((p, i) =>
        p.bold ? (
          <strong key={i}>{p.text}</strong>
        ) : p.code ? (
          <code key={i} className="font-mono text-[0.95em]">
            {p.text}
          </code>
        ) : (
          <span key={i}>{p.text}</span>
        ),
      )}
    </>
  );
}
