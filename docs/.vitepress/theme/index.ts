/// <reference types="vite/client" />
import { h } from 'vue';
import type { Theme } from 'vitepress';
import DefaultTheme from 'vitepress/theme';
import FeatureCarousel from './FeatureCarousel.vue';
import './style.css';

export default {
  extends: DefaultTheme,
  // The carousel sits on the home page, between the features and the page text.
  Layout: () => h(DefaultTheme.Layout, null, { 'home-features-after': () => h(FeatureCarousel) }),
} satisfies Theme;
