/**
 * Tabla genérica: la cabecera de una columna va alineada con sus celdas y las
 * clases que las visten existen. La cabecera estuvo mucho tiempo sin la suya:
 * salía en negrita y centrada, y los títulos de las columnas de cifras no
 * quedaban sobre ellas.
 */
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { Table } from "../Table";

const read = (relative: string) => readFileSync(fileURLToPath(new URL(relative, import.meta.url)), "utf8");
const CSS = read("../components.css");

afterEach(cleanup);

it("cabecera y celdas de cada columna comparten alineación, con reglas que la aplican", () => {
  render(
    <Table
      columns={[
        { key: "name", header: "Modelo", render: (row: { name: string; size: string }) => row.name },
        { key: "size", header: "Tamaño", align: "right", render: (row) => row.size },
      ]}
      rows={[{ name: "gpt-oss 20B", size: "12,1 GB" }]}
    />,
  );
  const headers = screen.getAllByRole("columnheader");
  const cells = screen.getAllByRole("cell");
  expect(headers.map((header) => header.className)).toEqual([
    "law-table__th law-table__th--left",
    "law-table__th law-table__th--right",
  ]);
  expect(cells.map((cell) => cell.className)).toEqual(["law-table__td--left", "law-table__td--right"]);
  expect(CSS).toMatch(/\.law-table__th\s*[,{]/);
  // Una sola regla alinea a la derecha la cabecera y la celda.
  const right = /([^{}]*\.law-table__th--right[^{}]*)\{([^{}]*)\}/.exec(CSS);
  expect(right?.[1]).toContain(".law-table__td--right");
  expect(right?.[2]).toMatch(/text-align:\s*right/);
});
