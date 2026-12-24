![KiriDB](.github/assets/kiridb-banner.png)

<p align="center">
  <strong>Fetch by key. Explore by similarity.</strong>
</p>

**KiriDB** is an in-memory database being built in Rust to bring **key-value lookups** and **vector search** together in
one store.

Sometimes you know exactly which item you want. Other times, you have a good example and want to see what else is close.
KiriDB aims to make the second request as natural as the first.

> [!WARNING]
> KiriDB is the spiritual successor to [Neru](https://github.com/thilapia/neru) and is still in **early development**.
> The ideas below describe where the project is headed.

## One photo, two questions

Imagine you're building a photo library. Someone opens a shot of a cabin in the fog.

**Open this photo.** The app knows the key, `photo:42`. A single lookup brings back the title, the date, and the
location of the original file.

**Show me more like this.** What caught their eye was the fog. Searching for “cabin” would miss a lake at dawn or a
forest disappearing into the clouds. Neither photo has any tags.

That's where a **vector** comes in. Your app supplies a list of numbers that represents visual features of each photo.
Comparing those lists gives the database a way to find photos that look alike, even when their filenames and captions
have nothing in common.

### Why store the record and its vector together?

Consider what happens when someone deletes the cabin photo. If the library and its search index live in separate
databases, the app has to update both. If the second update fails, a photo that no longer exists can keep turning up in
recommendations.

The design goal is simple. When a record changes, expires, or disappears, KiriDB should update what search can find.
That leaves the app with one place to write and one less sync job to maintain.

## Beyond photos

| App          | Fetch by key       | Explore by similarity                                          |
|--------------|--------------------|----------------------------------------------------------------|
| Notebook     | Open a saved note  | Find an old idea you phrased differently                       |
| Storefront   | Look up a product  | Find a similar design when the original sells out              |
| Support desk | Pull up a ticket   | Find earlier reports of the same issue in other words          |
| Game         | Load an item by ID | Suggest gear with a similar balance of speed, range, and power |

The game example shows how simple a vector can be. If every weapon already has ratings for speed, range, and power on a
scale of 1 to 10, those three numbers are a vector. A sword rated `[8, 3, 6]` might lead you to a dagger rated
`[9, 2, 6]` that fits the same play style.

## Design goals

### Start with a key

For a login session, a key, a value, and an expiration time may be all you need. KiriDB should be useful even if you
never store a single vector.

### Decide what to forget

A thumbnail cache can make room by dropping images it rarely serves. A catalog might need to refuse a new write to
protect existing records. You should be able to set a memory budget and choose what happens at the limit.

### Choose what survives a restart

Thumbnails are cheap to regenerate. Hours of carefully written captions are harder to replace. The plan is to let you
run entirely in memory or save data to disk with periodic snapshots, a log of individual writes, or both.

### Keep search useful as the collection grows

For a few hundred photos, checking every vector is a straightforward way to find the closest matches. For millions, an
index can narrow the search to promising candidates. That saves time at the cost of occasionally missing a closer match.
KiriDB aims to give you both options.

---

Released into the public domain under [the Unlicense](COPYING).
