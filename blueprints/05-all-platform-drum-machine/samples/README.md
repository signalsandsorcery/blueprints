# The drum samples

Sixty-four one-shots, eight for each drum. Signals & Sorcery made them with its own open-source tool,
[sas-sample-generator](https://github.com/shiehn/sas-sample-generator), which runs the text-to-sound model
Stable Audio 3. They are part of the [Signals & Sorcery drum pack](https://storage.googleapis.com/docs-assets/sas-drum-pack-v3-large.zip)
(1.4 GB, 24 kinds of drum, more than ten thousand one-shots, each with its prompt beside it), and lie here under this
repository's [license](../../../LICENSE).

## How they were chosen

By measurement, from 624 files whose prompts fitted. A file was left out if it clips, if its sound is slow to
begin, if it has a second hit in it, if it is cut off while it is still loud, or if its length and spectrum do not suit
the drum. Kicks sound between 40 and 64 Hz, low toms between 72 and 112 Hz and high toms between 130 and 270 Hz, so that
none of them sits on another's note. Of those left, one for each kit was taken, and then the ones most unlike those
already taken.

## What was done to them

- The start was cut to where the sound comes up: a tenth of its loudest sample is there within 2 ms. The end was faded to
  exact zero.
- They were resampled from 44.1 kHz to 48 kHz and stored as 16-bit mono WAV files.
- Each drum's eight sounds are equally loud: their loudest 50 ms, weighted as in ITU-R BS.1770. The level is the
  synthesized kit's, less 2 dB. A kick with much deep bass is up to 3 dB quieter, to leave room below the ceiling.

## The files

Numbers 1, 2 and 3 of every drum are the kits Acoustic, Electronic and Hip hop. The prompts of the later files name
other styles too.

| File | In the pack | Its prompt |
| --- | --- | --- |
| `kick-1.wav` | `kick/kick-4a2cf5d7.wav` | soundtrack aggressive kick drum one shot, sharp click, round low end, dry, no hi hats, no snare, no cymbals, no loop |
| `kick-2.wav` | `kick/kick-d8c71d1c.wav` | deep house vintage kick drum one shot, hard click transient, short punchy decay, dry, no hi hats, no snare, no cymbals, no loop |
| `kick-3.wav` | `kick/kick-b524baa9.wav` | trap woody kick drum one shot, hard click transient, short punchy decay, dry, no hi hats, no snare, no cymbals, no loop |
| `kick-4.wav` | `kick/kick-47e4a8dc.wav` | synthwave lush kick drum one shot, sharp click, short punchy decay, dry, no hi hats, no snare, no cymbals, no loop |
| `kick-5.wav` | `kick/kick-38237d86.wav` | ambient glassy kick drum one shot, tight attack, controlled low end, dry, no hi hats, no snare, no cymbals, no loop |
| `kick-6.wav` | `kick/kick-0a4892cb.wav` | smooth kick drum one shot, melodic techno character, tight attack, mono-compatible, no hi hats, no snare, no cymbals, no loop |
| `kick-7.wav` | `kick/kick-25edf401.wav` | melodic techno kick drum one shot, punchy body, short punchy decay, clean studio sample, no hi hats, no snare, no cymbals, no loop |
| `kick-8.wav` | `kick/kick-feebfc25.wav` | folk woody kick drum one shot, soft transient, short punchy decay, dry, no hi hats, no snare, no cymbals, no loop |
| `snare-1.wav` | `snare-standard/snare-standard-90b14353.wav` | heavy rock snare one shot, aggressive crack, tight body, dry, no melody |
| `snare-2.wav` | `snare-standard/snare-standard-3a4cd530.wav` | tuned 909 snare one shot, pitched crack, controlled tail, dry, no melody |
| `snare-3.wav` | `snare-standard/snare-standard-0a5e3bb7.wav` | lofi hip hop snare one shot, soft warm crack, vinyl crackle character, dry, no melody, no loop |
| `snare-4.wav` | `snare-standard/snare-standard-21079584.wav` | phonk lush snare drum one shot, tight body, short decay, dry, no kick, no hi hats, no cymbals, no loop |
| `snare-5.wav` | `snare-standard/snare-standard-ee5be7fd.wav` | trap mellow snare drum one shot, fat body, short decay, dry, no kick, no hi hats, no cymbals, no loop |
| `snare-6.wav` | `snare-standard/snare-standard-a0261d01.wav` | r&b snare drum one shot, snappy attack, quick decay, compressed, no kick, no hi hats, no cymbals, no loop |
| `snare-7.wav` | `snare-standard/snare-standard-a666b3fd.wav` | drill snare drum one shot, crisp snap, punchy body, mono-compatible, no kick, no hi hats, no cymbals, no loop |
| `snare-8.wav` | `snare-standard/snare-standard-7e19fa40.wav` | gospel snare one shot, organic warm crack, soulful character, dry, no loop |
| `hat-1.wav` | `hat-closed/hat-closed-ae818008.wav` | soundtrack closed hi hat one shot, crisp transient, snappy tail, filtered, no kick, no snare, no cymbals, no sustained tone, no loop |
| `hat-2.wav` | `hat-closed/hat-closed-4552ccab.wav` | progressive house saturated closed hi hat one shot, tight metallic tick, snappy tail, dry, no kick, no snare, no cymbals, no sustained tone, no loop |
| `hat-3.wav` | `hat-closed/hat-closed-bc4c4b60.wav` | atlanta trap hat one shot, processed bright chik, short controlled tone, dry, no loop |
| `hat-4.wav` | `hat-closed/hat-closed-0b8bf78f.wav` | liquid dnb hat one shot, soft warm click, smooth tone, dry, no melody |
| `hat-5.wav` | `hat-closed/hat-closed-c0e19940.wav` | dark drill hat one shot, processed click, short controlled tone, dry, no loop |
| `hat-6.wav` | `hat-closed/hat-closed-7a90a2da.wav` | metallic closed hi hat one shot, minimal techno character, tight metallic tick, clean studio sample, no kick, no snare, no cymbals, no sustained tone, no loop |
| `hat-7.wav` | `hat-closed/hat-closed-997dec86.wav` | drill closed hat one shot, dark sharp click, modern sampler tone, dry, no loop, no melody |
| `hat-8.wav` | `hat-closed/hat-closed-6f09dcb8.wav` | boom bap dusty closed hi hat one shot, bright shimmer, snappy tail, dry, no kick, no snare, no cymbals, no sustained tone, no loop |
| `open-1.wav` | `hat-open/hat-open-2d726720.wav` | world open hi hat one shot, crisp transient, snappy tail, dry, no kick, no snare, no crash, no loop |
| `open-2.wav` | `hat-open/hat-open-3c5df748.wav` | ambient techno glassy open hi hat one shot, sharp top end, short decay, dry, no kick, no snare, no crash, no loop |
| `open-3.wav` | `hat-open/hat-open-dce9d41e.wav` | smooth open hi hat one shot, hip-hop character, tight metallic tick, dry, no kick, no snare, no crash, no loop |
| `open-4.wav` | `hat-open/hat-open-b5c55332.wav` | classic 909 open hi hat one shot, bright sizzle, medium decay, dry, no loop |
| `open-5.wav` | `hat-open/hat-open-4b6d4386.wav` | tech house dusty open hi hat one shot, sharp top end, tight decay, dry, no kick, no snare, no crash, no loop |
| `open-6.wav` | `hat-open/hat-open-07fd03aa.wav` | tube saturated open hat one shot, warm tube tone, bright sizzle, dry, no loop |
| `open-7.wav` | `hat-open/hat-open-344972f9.wav` | 2-step open hi hat one shot, crisp transient, snappy tail, lo-fi, no kick, no snare, no crash, no loop |
| `open-8.wav` | `hat-open/hat-open-829faf03.wav` | techno clean open hi hat one shot, sharp top end, tight decay, dry, no kick, no snare, no crash, no loop |
| `clap-1.wav` | `clap/clap-15e1dce3.wav` | ambient warm clap one shot, wide stack, dry snap, dry, no kick, no snare, no hi hats, no sustained tone, no loop |
| `clap-2.wav` | `clap/clap-2342e602.wav` | fat clap one shot, uk garage character, sharp single clap, vinyl-warmed, no kick, no snare, no hi hats, no sustained tone, no loop |
| `clap-3.wav` | `clap/clap-75712934.wav` | memphis mellow clap one shot, sharp single clap, short decay, dry, no kick, no snare, no hi hats, no sustained tone, no loop |
| `clap-4.wav` | `clap/clap-061ef981.wav` | smooth clap one shot, phonk character, wide stack, saturated, no kick, no snare, no hi hats, no sustained tone, no loop |
| `clap-5.wav` | `clap/clap-12b54600.wav` | woody clap one shot, breakbeat character, sharp single clap, dry, no kick, no snare, no hi hats, no sustained tone, no loop |
| `clap-6.wav` | `clap/clap-b8dc6cb8.wav` | hollow clap one shot, chamber character, layered claps, vinyl-warmed, no kick, no snare, no hi hats, no sustained tone, no loop |
| `clap-7.wav` | `clap/clap-41d14e94.wav` | big room clap one shot, sharp single clap, controlled decay, vinyl-warmed, no kick, no snare, no hi hats, no sustained tone, no loop |
| `clap-8.wav` | `clap/clap-b93069a9.wav` | metallic clap one shot, world character, tight snappy transient, saturated, no kick, no snare, no hi hats, no sustained tone, no loop |
| `lotom-1.wav` | `tom-low/tom-low-95ae4561.wav` | bebop low tom one shot, classic acoustic deep tom, vintage tone, dry, no melody |
| `lotom-2.wav` | `tom-low/tom-low-aee86ba3.wav` | big room hollow low tom one shot, punchy body, controlled tail, dry, no kick, no snare, no cymbals, no tuned drum, no loop |
| `lotom-3.wav` | `tom-low/tom-low-ed575597.wav` | phonk low tom one shot, dark muffled deep tom, lo-fi character, dry, no loop |
| `lotom-4.wav` | `tom-low/tom-low-b68f2ff4.wav` | dusty low tom one shot, big room character, warm hit, dry, no kick, no snare, no cymbals, no tuned drum, no loop |
| `lotom-5.wav` | `tom-low/tom-low-09000fc1.wav` | lo-fi hip-hop low tom one shot, round attack, controlled tail, dry, no kick, no snare, no cymbals, no tuned drum, no loop |
| `lotom-6.wav` | `tom-low/tom-low-f20bc2cc.wav` | hip-hop lush low tom one shot, warm hit, controlled tail, dry, no kick, no snare, no cymbals, no tuned drum, no loop |
| `lotom-7.wav` | `tom-low/tom-low-5d55b2a5.wav` | bright low tom one shot, phonk character, round attack, clean studio sample, no kick, no snare, no cymbals, no tuned drum, no loop |
| `lotom-8.wav` | `tom-low/tom-low-a1526932.wav` | modern trap low tom one shot, deep crisp tom, controlled tone, dry, no loop |
| `hitom-1.wav` | `tom-hi/tom-hi-f9385859.wav` | acoustic high tom one shot, full bodied stick hit, natural decay, dry, no melody |
| `hitom-2.wav` | `tom-hi/tom-hi-a269c079.wav` | smooth high tom one shot, minimal techno character, deep thud, saturated, no kick, no snare, no cymbals, no tuned drum, no loop |
| `hitom-3.wav` | `tom-hi/tom-hi-bfef8db3.wav` | trap high tom one shot, sharp bright tom, modern hip hop, dry, no loop, no melody |
| `hitom-4.wav` | `tom-hi/tom-hi-8252b44c.wav` | memphis high tom one shot, deep thud, controlled tail, dry, no kick, no snare, no cymbals, no tuned drum, no loop |
| `hitom-5.wav` | `tom-hi/tom-hi-b88c0ff2.wav` | progressive house woody high tom one shot, punchy body, resonant body, dry, no kick, no snare, no cymbals, no tuned drum, no loop |
| `hitom-6.wav` | `tom-hi/tom-hi-829c58bb.wav` | brushed high tom one shot, soft swept tom, gentle attack, dry, no loop |
| `hitom-7.wav` | `tom-hi/tom-hi-dbf8d7b8.wav` | neo-soul metallic high tom one shot, round attack, short decay, dry, no kick, no snare, no cymbals, no tuned drum, no loop |
| `hitom-8.wav` | `tom-hi/tom-hi-d29d6e04.wav` | electro high tom one shot, warm hit, medium decay, clean studio sample, no kick, no snare, no cymbals, no tuned drum, no loop |
| `rim-1.wav` | `snare-rim/snare-rim-1e1d1e1a.wav` | sidestick one shot, classic acoustic snare rim click, warm woody character, dry, no loop |
| `rim-2.wav` | `snare-rim/snare-rim-c0b00c6c.wav` | psytrance rim one shot, hard processed click, tight short attack, dry, no loop |
| `rim-3.wav` | `snare-rim/snare-rim-c2822e21.wav` | dusty rimshot snare one shot, r&b character, snappy attack, dry, no kick, no hi hats, no cymbals, no long tail, no loop |
| `rim-4.wav` | `snare-rim/snare-rim-41dc0322.wav` | 909 rim shot one shot, sharp electronic click, very short decay, dry, no loop |
| `rim-5.wav` | `snare-rim/snare-rim-59671fd4.wav` | jazz rimshot snare one shot, fat body, short decay, vinyl-warmed, no kick, no hi hats, no cymbals, no long tail, no loop |
| `rim-6.wav` | `snare-rim/snare-rim-d9770752.wav` | neo-soul rimshot snare one shot, sharp crack, quick decay, tape-saturated, no kick, no hi hats, no cymbals, no long tail, no loop |
| `rim-7.wav` | `snare-rim/snare-rim-06e5ae6c.wav` | lo-fi hip-hop woody rimshot snare one shot, snappy attack, controlled tail, dry, no kick, no hi hats, no cymbals, no long tail, no loop |
| `rim-8.wav` | `snare-rim/snare-rim-45a4ba31.wav` | indie rock rim one shot, soft natural click, warm body, dry, no loop |
