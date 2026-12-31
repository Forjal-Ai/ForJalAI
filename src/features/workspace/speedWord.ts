/**
 * La velocidad de un modelo en palabras, para Sencillo. Los límites son
 * criterio propio: se lee a unas 4 o 5 palabras por segundo, que son 6 o 7
 * tokens, así que por debajo de 5 se espera al modelo.
 */
export type SpeedWord = "veryFast" | "quick" | "reading" | "behind";

export function speedWord(tokensPerSecond: number): SpeedWord {
  if (tokensPerSecond >= 40) return "veryFast";
  if (tokensPerSecond >= 15) return "quick";
  return tokensPerSecond >= 5 ? "reading" : "behind";
}
