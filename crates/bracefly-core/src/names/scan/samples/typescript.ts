export type Name = string | number;
export enum Water { High, Low = 2 }
export interface Tide extends Base, Other<Name> {
  readonly height: number;
  time?: Date;
  at(hour: number): Tide;
}
abstract class Harbor<T> extends Place implements Named {
  static count = 0;
  #rows: Tide[] = [];
  private readonly map = new Map<string, Tide>();
  get first(): Tide { return this.#rows[0]; }
  async load<K>(name: K, { deep = true }: Options = {}): Promise<Tide[]> {
    const local = 3;
    this.loaded = true;
    return [];
  }
  onClose = (event: Event) => { };
}
export const LIMIT = 3, other = "a";
export const draw = async (rows: Tide[]): Promise<void> => {
  let local = 1;
};
export default function main() {}
