// A made-up module.
import type { Config } from "./config";

export interface Options {
  name: string;
  size?: number;
  readonly tags: string[];
  [extra: string]: unknown;
}

type Handler<T> = (event: T) => void;

enum Color { Red, Green = 2 }

@Component({ selector: "app-root" })
export abstract class Service<T extends object> implements Disposable {
  private readonly cache = new Map<string, T>();
  protected count: number = 0;

  constructor(private options: Options) {}

  public find<K extends keyof T>(key: K, fallback?: T[K]): T[K] | undefined {
    const value = this.cache.get(key as string) as T[K];
    return value ?? fallback;
  }

  abstract dispose(): void;
}

declare module "virtual" {
  export const VERSION: string;
}

const ratio = 1 / 3, angle = <number>value;
function isText(x: unknown): x is string {
  return typeof x === "string";
}
