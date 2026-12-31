/** Cifras, horas y fechas en es-ES (T1.8). */
import { describe, expect, it } from "vitest";
import { formatClockTime, formatDateTime, formatDecimal } from "../format";

describe("format (es-ES)", () => {
  it("usa coma decimal y punto de miles, con los decimales pedidos", () => {
    expect(formatDecimal(31.34)).toBe("31,3");
    expect(formatDecimal(21.7, 1)).toBe("21,7");
    expect(formatDecimal(123.6, 0)).toBe("124");
    expect(formatDecimal(0, 1)).toBe("0,0");
    expect(formatDecimal(12_345.67, 1)).toBe("12.345,7");
  });

  it("hora en 24 h y fecha día/mes/año, sin depender del idioma del sistema", () => {
    // 2026-12-13 14:05:09 en la hora local de la máquina de pruebas.
    const instant = new Date(2026, 11, 13, 14, 5, 9).getTime();
    expect(formatClockTime(instant)).toBe("14:05:09");
    expect(formatDateTime(instant)).toBe("13/12/2026, 14:05:09");
  });
});
