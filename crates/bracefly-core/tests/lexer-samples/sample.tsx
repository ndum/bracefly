// A made-up component in TSX.
import { useMemo } from "react";

type Props = { items: string[]; onPick: (item: string) => void };

const identity = <T,>(value: T): T => value;

export function Picker({ items, onPick }: Props) {
  const sorted = useMemo(() => [...items].sort(), [items]);
  return (
    <ul>
      {sorted.map((item) => (
        <li key={item} onClick={() => onPick(item)}>
          {item}
        </li>
      ))}
    </ul>
  );
}
