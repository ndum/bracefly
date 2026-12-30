#!/usr/bin/env node
// A made-up component.
import React, { useState } from "react";
import * as path from 'node:path';

const MAX_ITEMS = 10;
const pattern = /^[a-z/]+\d*$/gi;
const half = total / 2 / count;

/**
 * Renders a list.
 */
export default function List({ items, title = "Items" }) {
  const [open, setOpen] = useState(false);
  const toggle = () => setOpen(!open);
  const label = `Shown: ${items.length > 0 ? `${items.length} items` : "none"}\n`;
  const style = { color: "red", 'font-size': 12, [key]: 1.5e3 };
  if (items.length < MAX_ITEMS && open) {
    console.log(label, style?.color, this.#count);
  }
  return (
    <div className="list" onClick={toggle}>
      <h1>{title} &amp; more</h1>
      {/* a comment in JSX */}
      {items.map((item) => (
        <Item key={item.id} {...item} />
      ))}
      <p>Don't panic</p>
    </div>
  );
}

class Store {
  #count = 0;
  static create() {
    return new Store();
  }
  async *entries() {
    for await (const entry of this.list) yield entry;
  }
  get size() { return this.#count; }
}

const fetchAll = async (urls) => Promise.all(urls.map((url) => fetch(url)));
let text = `first line
second line with ${value}`;
