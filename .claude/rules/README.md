---
paths:
  - ".claude/rules/**/*.md"
---
# Writing rules

A good rule changes a decision we care about, leaves other decisions alone and stays correct as the code
changes.

- Name the choice between two plausible ways to do it, which one we take, and why. Advice that fits both is
  dropped.
- Take the narrowest `paths` where the rule holds, and give each decision one home.
- Say nothing that the compiler, clippy, rustfmt or a test already checks.
- Describe responsibilities and contracts, not today's names, signatures or steps. No code samples.
- Use words a newcomer understands without the other rules.

Before adding one, ask:

1. What mistake would somebody plausibly make without it, and what does it cost?
2. Can a reviewer point at a violation and at its fix?
3. Which good code would it forbid? Narrow it until that code passes.
4. Does an unrelated task still get the simplest solution?
