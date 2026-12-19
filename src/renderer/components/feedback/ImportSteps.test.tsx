import { cleanup, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { ImportSteps } from "./ImportSteps";

afterEach(cleanup);

describe("ImportSteps", () => {
  it("lists the three steps in order inside a labelled ordered list", () => {
    render(<ImportSteps current={1} />);

    const list = screen.getByRole("list", { name: "Pasos de la importación" });
    expect(list.tagName).toBe("OL");
    expect(within(list).getAllByRole("listitem").map((item) => item.textContent)).toEqual([
      expect.stringContaining("Elegir archivo"),
      expect.stringContaining("Revisar"),
      expect.stringContaining("Confirmar")
    ]);
  });

  it.each([
    [1, "Elegir archivo"],
    [2, "Revisar"],
    [3, "Confirmar"]
  ] as const)("marks only step %i as the current step", (current, label) => {
    render(<ImportSteps current={current} />);

    const currentItems = screen.getAllByRole("listitem").filter((item) => item.getAttribute("aria-current") === "step");
    expect(currentItems).toHaveLength(1);
    expect(currentItems[0]).toHaveTextContent(label);
  });

  it("says in text which steps are done and which is current, not only by colour", () => {
    render(<ImportSteps current={2} />);

    const [first, second, third] = screen.getAllByRole("listitem");
    expect(first).toHaveTextContent("completado");
    expect(second).toHaveTextContent("paso actual");
    expect(third).not.toHaveTextContent("completado");
    expect(third).not.toHaveTextContent("paso actual");
  });
});
