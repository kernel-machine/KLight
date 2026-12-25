<script setup lang="ts">
// The carousel of the home page: the best features of KLight, one
// screenshot each. The screenshots come from ui/docs-shots/home.shots.ts.
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { withBase } from 'vitepress';
import threeD from '../../images/shots/home-3d.png';
import consoleShot from '../../images/shots/home-console.png';
import cues from '../../images/shots/home-cues.png';
import matrix from '../../images/shots/home-matrix.png';
import desk from '../../images/shots/home-desk.png';
import sandbox from '../../images/shots/home-sandbox.png';

const slides = [
  {
    src: threeD,
    title: 'See your show in 3D',
    alt: 'The 3D stage view of KLight: orange, red and white beams from pars, a pixel bar and moving heads',
    text: 'Every light drawn with the color, intensity and position it is sent, beams included. Program a whole show on a laptop, with no lights connected.',
    link: '/reference/screens/stage',
  },
  {
    src: consoleShot,
    title: 'A console made for your show',
    alt: 'A virtual console in KLight, with buttons and faders to play the lights',
    text: 'Buttons, faders and frames placed where you want them, played with the mouse, a touch screen or a MIDI controller.',
    link: '/how-to/live/virtual-console',
  },
  {
    src: cues,
    title: 'Cue lists for theatre',
    alt: 'A theatre cue list in KLight, with the cues and their times',
    text: 'Record the stage as cues, give them fades and delays, and run the show with GO.',
    link: '/how-to/programming/cue-lists',
  },
  {
    src: matrix,
    title: 'Pixel and movement effects',
    alt: 'The matrix effect editor of KLight',
    text: 'Chases, waves, rainbows and text on pixel bars, circles and fans on moving heads, all in time with the music.',
    link: '/how-to/programming/matrix',
  },
  {
    src: desk,
    title: 'Say what you want, not which channel',
    alt: 'The Simple Desk of KLight, with the selected lights and their settings',
    text: 'Pick some lights and ask for a color, a position or a beam: KLight works out the values of each fixture.',
    link: '/concepts/intentions',
  },
  {
    src: sandbox,
    title: 'Edit during the show, unseen',
    alt: 'The KLight sandbox open during a show',
    text: 'The sandbox lets you change the show while the audience keeps seeing it as it was, until you commit.',
    link: '/concepts/sandbox',
  },
];

const DELAY = 6000;
const current = ref(0);
let timer: ReturnType<typeof setInterval> | undefined;

function go(i: number) {
  current.value = (i + slides.length) % slides.length;
}
function start() {
  stop();
  if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  timer = setInterval(() => go(current.value + 1), DELAY);
}
function stop() {
  if (timer !== undefined) clearInterval(timer);
  timer = undefined;
}
/** A click on the controls stops the autoplay: the reader has taken over. */
function pick(i: number) {
  stop();
  go(i);
}
function onKey(e: KeyboardEvent) {
  if (e.key === 'ArrowLeft') pick(current.value - 1);
  if (e.key === 'ArrowRight') pick(current.value + 1);
}

onMounted(start);
onBeforeUnmount(stop);
</script>

<template>
  <section
    class="carousel"
    aria-roledescription="carousel"
    aria-label="What KLight can do"
    tabindex="0"
    @mouseenter="stop"
    @mouseleave="start"
    @focusin="stop"
    @keydown="onKey"
  >
    <div class="frame">
      <a
        v-for="(s, i) in slides"
        :key="s.src"
        class="slide"
        :class="{ on: i === current }"
        :href="withBase(s.link)"
        :aria-hidden="i !== current"
        :tabindex="i === current ? 0 : -1"
        role="group"
        aria-roledescription="slide"
        :aria-label="`${i + 1} of ${slides.length}: ${s.title}`"
      >
        <img :src="s.src" :alt="s.alt" :loading="i === 0 ? 'eager' : 'lazy'" />
      </a>
      <button class="arrow prev" aria-label="Previous" @click="pick(current - 1)">‹</button>
      <button class="arrow next" aria-label="Next" @click="pick(current + 1)">›</button>
    </div>
    <div class="caption" aria-live="polite">
      <h3>
        <a :href="withBase(slides[current].link)">{{ slides[current].title }}</a>
      </h3>
      <p>{{ slides[current].text }}</p>
    </div>
    <div class="dots" role="tablist" aria-label="Choose a feature">
      <button
        v-for="(s, i) in slides"
        :key="s.src"
        role="tab"
        :aria-selected="i === current"
        :aria-label="s.title"
        :class="{ on: i === current }"
        @click="pick(i)"
      />
    </div>
  </section>
</template>

<style scoped>
.carousel {
  margin: 48px auto 56px;
  max-width: 1152px;
  padding: 0 24px;
  outline: none;
}
.frame {
  position: relative;
  aspect-ratio: 16 / 10;
  border: 1px solid var(--vp-c-divider);
  border-radius: 12px;
  overflow: hidden;
  background: #0f1115;
  box-shadow: 0 12px 40px rgba(0, 0, 0, 0.25);
}
.slide {
  position: absolute;
  inset: 0;
  opacity: 0;
  transition: opacity 0.6s ease;
  pointer-events: none;
}
.slide.on {
  opacity: 1;
  pointer-events: auto;
}
.slide img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}
.arrow {
  position: absolute;
  top: 50%;
  transform: translateY(-50%);
  width: 44px;
  height: 44px;
  border-radius: 50%;
  border: 1px solid rgba(255, 255, 255, 0.2);
  background: rgba(15, 17, 21, 0.7);
  color: #fff;
  font-size: 28px;
  line-height: 40px;
  cursor: pointer;
  opacity: 0;
  transition: opacity 0.2s;
}
.frame:hover .arrow,
.arrow:focus-visible {
  opacity: 1;
}
.prev {
  left: 12px;
}
.next {
  right: 12px;
}
.caption {
  text-align: center;
  margin-top: 20px;
  min-height: 84px;
}
.caption h3 {
  margin: 0;
  font-size: 22px;
  font-weight: 600;
}
.caption h3 a {
  color: var(--vp-c-text-1);
  text-decoration: none;
}
.caption h3 a:hover {
  color: var(--vp-c-brand-1);
}
.caption p {
  margin: 8px auto 0;
  max-width: 640px;
  color: var(--vp-c-text-2);
  line-height: 1.6;
}
.dots {
  display: flex;
  justify-content: center;
  gap: 10px;
  margin-top: 12px;
}
.dots button {
  width: 10px;
  height: 10px;
  border-radius: 50%;
  border: none;
  padding: 0;
  background: var(--vp-c-divider);
  cursor: pointer;
  transition: background 0.2s, transform 0.2s;
}
.dots button.on {
  background: var(--vp-c-brand-1);
  transform: scale(1.3);
}
@media (max-width: 640px) {
  .carousel {
    padding: 0 16px;
    margin: 32px auto 40px;
  }
  .arrow {
    opacity: 1;
    width: 36px;
    height: 36px;
    font-size: 22px;
    line-height: 32px;
  }
  .caption h3 {
    font-size: 18px;
  }
}
@media (prefers-reduced-motion: reduce) {
  .slide,
  .dots button {
    transition: none;
  }
}
</style>
