# Consistency, words and accessibility

| Id | Check | Fails when |
|---|---|---|
| U1 | Does everything come from the design system? | A colour, size, space, radius, type size or duration is written in `crates/ui` instead of coming from the tokens; a component that the system or the kit has was built again. Search the changed files for `px(`, `rgb`, `hsla`, `opacity` and `Duration` |
| U2 | Does one role look the same everywhere? | Headers, rows, tiles, fields, chips, empty states or notices of one kind differ between pages in height, padding, radius or type |
| U3 | Does one colour mean one thing? | The accent means selected here and running there; the colour of a kind of function is also used for a state |
| U4 | Does one thing have one name? | Two words for one thing, one word for two, or a word that differs from QLC+ without a reason |
| U5 | Are texts short, in sentence case and in the user's words? | Title Case, ALL CAPS, words from the code, a label that needs its tooltip to be understood |
| U6 | Does a state only name itself, and does text explain only the unexpected? | A state is a sentence instead of a word or two, such as "Not plugged in"; a text announces what the user expects anyway, such as "It connects as soon as it is" or "Can restart alone while the show goes on". The other way round: something unexpected happens, or the user has to act, and the text does not say so |
| U7 | Is it readable? | Text below 4.5:1, or large text, icons and edges that carry meaning below 3:1, in either theme. Measure with `contrast` on the weakest state |
| U8 | Does it work without colour vision and without a mouse? | A state by colour alone, something that Tab does not reach, focus that cannot be seen |
| U9 | Does an assistive tool get it? | A clickable part without role, name or state in the code |
| U10 | Do dark and light both look intended? | A colour, shadow or icon works in one theme only |
