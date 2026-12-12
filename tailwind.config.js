/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      fontFamily: {
        sans: ['"Inter Variable"', "Inter", "Segoe UI", "system-ui", "sans-serif"],
        display: ["Sora", '"Inter Variable"', "Segoe UI", "sans-serif"],
      },
      colors: {
        ink: { 950: "#08090e", 900: "#0b0c12", 850: "#0f1018", 800: "#13141e", 700: "#1a1c28", 600: "#252838" },
        accent: "rgb(var(--accent) / <alpha-value>)",
        accent2: "rgb(var(--accent2) / <alpha-value>)",
      },
      boxShadow: {
        glass: "0 1px 0 0 rgba(255,255,255,0.05) inset, 0 20px 50px -20px rgba(0,0,0,0.7)",
        glow: "0 0 0 1px rgb(var(--accent) / 0.35), 0 8px 30px -6px rgb(var(--accent) / 0.45)",
      },
    },
  },
  plugins: [],
};
