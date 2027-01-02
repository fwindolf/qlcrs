# The pictures of the tour

The overview of the tour shows each topic as it was in QLC+ 4 and as it is now. All pictures are of one made-up show,
`Demo.qxw`. They are in `design/tour`, in German and English, and go into the program through
`crates/ui/src/app/tour/pictures.rs`.

When the modern look changes, take the new ones again:

```sh
export QLC_RESOURCES=<the resources folder of QLC+>
cargo build -p qlcrs-ui
for age in old new; do for language in de en; do tools/tour/shots.sh $age $language /tmp/shots; done; done
python3 tools/tour/cut.py /tmp/shots design/tour
```

- The old ones need QLC+ 4.14.3 as `qlcplus`, and `openbox`. They only change if the show does. `cut.py`
  leaves alone what it has no screenshots for.
- Both need `Xvfb`, `xdotool`, ImageMagick, and Python with Pillow.
- `shots.sh` clicks at fixed places, and `cut.py` draws its lines at fixed places. So look at every picture afterwards.
- A new topic needs a line in `NEW` of `cut.py`, its name in `pictures.rs`, and one in `OLD` if QLC+ 4 has it, too.
