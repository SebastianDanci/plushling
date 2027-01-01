---
name: create-pet
description: Makes a desktop pet that floats over the person's apps and shows what their Claude chats are doing. Works from photos of a real plushie, pet or object, from a drawing, or from a description alone. Also changes a pet made earlier and adds one that someone shared. Use when the person wants their own desktop pet, wants their plushie or a character on their screen, or drops in a picture and asks for a pet.
argument-hint: "[who it should be, or drop in photos]"
allowed-tools: Bash(~/.plushling/app/plushling-maker.exe *) PowerShell(~/.plushling/app/plushling-maker.exe *) Bash("${CLAUDE_PLUGIN_ROOT}/windows/plushling.exe" start) PowerShell(& "${CLAUDE_PLUGIN_ROOT}/windows/plushling.exe" start) Read(~/.plushling/**) Edit(~/.plushling/work/**) Edit(~/.plushling/recipes/**)
---

# Make a desktop pet

What they asked for: $ARGUMENTS

One program does all the work: `~/.plushling/app/plushling-maker.exe <command>`. Below it is called `maker`. It works offline, costs nothing and needs nothing else installed. `maker help` lists every command.

- Type it exactly like that, in Bash and in PowerShell: starting with `~/`, without quotes around the program and without `&`. Written any other way, or together with `cd`, loops or pipes, the person is asked for permission every time. Several calls at once are fine.
- If that file isn't there yet, the plugin was only just added. This puts it there: `"${CLAUDE_PLUGIN_ROOT}/windows/plushling.exe" start` (in PowerShell with `& ` in front).

Ground rules:

- Keep all your files in `~/.plushling/work/<pet>/`. There you can read and write without the person being asked, and old files are cleared away by themselves. File names are kept short below; write the whole path.
- Change files with Edit and Write, not with `sed`, and don't use `mkdir` or `cp`: Write and the maker make folders by themselves, and every other command asks the person for permission. This computer may have no Python or Node.
- Photos are private. Never upload them anywhere, and never use a paid or online service for this.
- Look at every picture you make (open it with Read) before you go on. What you see decides, not what you expect.
- The person may know nothing about computers. Keep what you tell them short and free of technical words.

## What did they give you?

| They have | Do this |
| :- | :- |
| Photos of something real: a plushie, a dog, a mug | [From photos](#from-photos) |
| A drawing, or a picture of a character | [From a picture](#from-a-picture) |
| Only words | [From words](#from-words) |
| A pet someone shared (a `.pet` file, or a zip made for Codex), or a finished pet sheet | `maker import <file>`, then [finish](#finish) |
| A pet made in an earlier chat, and a wish | `maker list` shows the file each pet was made from. Change that file and run `make` on it again with the same name |
| Nothing yet | Ask one thing: "Who should your pet be? Drop in a photo, or describe a character." |

Pictures dropped into the chat have no file name you can use. `maker photos ~/.plushling/work/<pet>` saves every picture from this chat in that folder. Read them to see which is which.

If you don't know what the pet is called, pick a fitting name yourself and say that it can be changed.

## From photos

Nothing gets redrawn: the real thing is cut out, its own arms are swung, its eyes blink. So a good photo is half the work. Pick the one that shows it **from the front, completely, standing straight, evenly lit, without big creases, and with its arms visible**. If none is perfect, use the best one.

**1. Read off the places.** `maker ruler photo-1.jpg ruler.png` draws numbered lines over the photo. `X` counts to the right (yellow numbers), `Y` counts down (white on blue), and the longer side of the photo is always 1000. Then enlarge parts of it, several at once, and read the numbers there:

`maker ruler photo-1.jpg part.png --area 300,120,500,320 --area 500,120,700,320` (left, top, right, bottom) saves `part-1.png`, `part-2.png` and so on.

Use areas of about 200 x 200 all the way along the outline, and about 100 x 100 for each eye and each arm. This is worth the time: every place you guess from the small picture is 5 to 10 off.

**2. Write the recipe**, as a `.json` file next to the photo. The numbers here are made up; yours come from your own enlargements:

```json
{
  "photo": "photo-1.jpg",
  "outline": [402,161, 431,148, 466,143, 503,147, 537,160],
  "eyes": [[427,268, 26,30], [519,271, 26,29]],
  "arms": [
    { "joint": [348,452], "shape": [352,436, 322,448, 291,482, 279,521, 292,538, 318,529, 343,497, 356,468] },
    { "joint": [598,449], "shape": [594,433, 625,446, 655,478, 668,519, 654,536, 629,526, 604,495, 591,465] }
  ],
  "snap": 6
}
```

- `outline`: a line once around the whole thing, as x, y, x, y and so on, in order. Use 50 to 90 points (this example is cut short), right on the edge, closer together in curves. Include everything that belongs to it: ears, mane, tail, feet.
- `snap`: how far the line may be pulled to the real edge. 10 if you traced roughly, 4 to 6 if you traced closely.
- `eyes`: middle x, middle y, width, height of each eye. When it blinks or smiles, they are covered with the fabric around them and a stitch is drawn there. Leave them out if they are large, shiny or hidden.
- `arms`: `joint` is where the arm is attached, `shape` goes around the arm alone. The pet waves, cheers and types with them. Short stubs and little paws count too. Leave them out if there are none or they can't be told apart from the body. The pet then hops, leans and squashes instead, which also looks good.
- `white` (optional): `[x, y]` of a spot that is white in real life. Takes out a yellow or blue cast from lamps. Check the result, since it can overdo it.
- `light` (optional): how much brighter the pet is than the photo. `make` works this out and names the value. Only if the pet then looks too dark, too pale or too garish next to the photo, set a value about 0.1 above or below that one.
- `more` (optional): other photos for single poses, such as `"more": { "facing right": { "photo": "photo-2.jpg", "outline": [...] } }`. The names are `facing right`, `facing left`, `waving`, `cheering`, `sad`, `asking`. Usually one front photo looks better, because the pet then stays the same in every pose.

**3. Check the cut.** `maker ruler recipe.json check.png` shows the photo with your marks. The red line is what you traced. The dark, purplish part is what will really be cut away, after `snap`. Look all the way around, enlarged with `--area`: is any background left, or any part of the toy gone? Then move those points, or lower `snap` if the cut jumps to something in the background. Do the eye and arm shapes fit tightly?

**4. Make it.** `maker make recipe.json --name "Biscuit" --about "A round, sleepy bear."`

**5. Look at both pictures** it names. In the close-up, look for dirty edges, arms that leave something behind, and eyes that don't close properly. In the other one, which has every frame in small, see whether it looks right at the size it will have on the screen. Fix the recipe in your work folder and make it again with the same name. Two or three rounds are normal. (`make` also keeps a copy of the recipe and the photos with the pet, for later chats.)

## From a picture

- **One character on a plain or see-through background**: `maker make picture.png --name "…" --about "…"`. Every animation is acted out with that one picture.
- **Anything else behind it**: treat it like a photo, with an outline, and with eyes and arms if they are clear. That also gives it a blink and a wave, so it is worth doing for plain backgrounds too.
- **A sheet with 8 poses** in two rows of four: `maker make sheet.png --name "…"`. The order is: standing, blinking, waving, asking (head tilted), cheering, sad, working 1, working 2. For another layout add `--grid 8x1`.
- **Ready-drawn frames for one animation**: add `--strip working=frames.png`.

## From words

Draw the character yourself. `maker example ~/.plushling/work/<pet>/<pet>.html` saves a finished drawing there: one set of body parts, put together into the 8 poses on one flat background. Read it first. Its notes say how big a pose can be and what each pose is for.

1. Redraw the parts into the new character: silhouette first, then colours, face, markings and one thing that makes it special. Let that thing join in: a plant that droops when it's sad, a tail that goes up when it's happy. Don't just recolour the bunny.
2. Keep the size of the page, the order of the poses, and one flat background colour that the character doesn't have. Keep everything in this one file, too: while it is drawn, it can't load other files or anything from the internet.
3. `maker draw pet.html look.png`, look at it closely, and improve it until you would want it on your own screen.
4. `maker make pet.html --name "…" --about "…"`. It moves and bends your 8 poses into all the frames, also for walking and breathing. In the two pictures it names, check that the face still reads at the small size, on light and on dark, that nothing covers the eyes or the mouth, and that nothing jumps about between the frames of one row. To improve it, change the drawing in your work folder and make it again with the same name.

It is shown only about as tall as a thumb, so: big head, small body, few but clear details, soft shading, and a darker line around it so that it shows up on light and dark windows.

## Finish

`make` and `import` put the pet on the screen, and say `on the screen: yes` once it can be seen. If they say anything else, tell the person that instead. Then, in two or three short sentences:

- who is on their screen now,
- that a right-click on the pet lets them switch pets, change its size or hide it,
- after photos: what a better photo would improve, but only if you can name the flaw you saw,
- after words: that you can write them a prompt for a free picture tool they already use, if they'd like it painted more richly or more like a real plushie. If they want that, `maker prompt` shows a text to fill in. Then make the pet from the picture they bring back.
