const examples = document.querySelectorAll(".example");

function showExample(selected) {
  for (const example of examples) {
    example.hidden = example !== selected;
    const button = example.previousElementSibling.firstElementChild;
    button.setAttribute("aria-expanded", !example.hidden);
    button.setAttribute("aria-disabled", !example.hidden);
  }
}

for (const example of examples) {
  const title = example.previousElementSibling;
  const button = document.createElement("button");
  button.type = "button";
  button.textContent = title.textContent;
  button.setAttribute("aria-controls", example.id);
  button.addEventListener("click", () => {
    if (!example.hidden) return;
    showExample(example);
    button.scrollIntoView({ block: "nearest" });
  });
  title.replaceChildren(button);
}
showExample(examples[0]);
document.querySelector(".examples").classList.add("interactive");

const copy = document.querySelector(".command button");
const command = document.querySelector("#command");
const feedback = document.querySelector('[role="status"]');
copy.hidden = false;
copy.addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText(command.textContent);
    feedback.textContent = "Install command copied.";
  } catch {
    const range = document.createRange();
    range.selectNodeContents(command);
    const selection = window.getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
    feedback.textContent = "Command selected. Press Command+C to copy.";
  }
});
