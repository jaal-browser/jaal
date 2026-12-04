import { Hero } from "@/components/Hero";
import { Closing, Engine, Library, Questions, Spaces } from "@/components/Sections";

export default function Home() {
  return (
    <main>
      <Hero />
      <Spaces />
      <Library />
      <Engine />
      <Questions />
      <Closing />
    </main>
  );
}
