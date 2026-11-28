"""Keep current icon exports consistent across visible sizes and legacy paths."""
from pathlib import Path
import subprocess,sys,tempfile,unittest
import xml.etree.ElementTree as ET

ROOT=Path(__file__).resolve().parents[1]

def assert_equal_grid(test,path):
    svg=ET.parse(path).getroot();rects=svg.findall('{http://www.w3.org/2000/svg}rect')
    test.assertEqual(len(rects),4,str(path))
    shapes={(r.get('width'),r.get('height'),r.get('rx'),r.get('stroke-width',svg.get('stroke-width'))) for r in rects}
    test.assertEqual(len(shapes),1,str(path))
    xs=sorted({float(r.get('x')) for r in rects});ys=sorted({float(r.get('y')) for r in rects})
    test.assertEqual(len(xs),2);test.assertEqual(xs,ys)
    test.assertEqual({(float(r.get('x')),float(r.get('y'))) for r in rects},{(x,y) for x in xs for y in ys})
    width=float(rects[0].get('width'));stroke=float(svg.get('stroke-width'))
    test.assertEqual(width,float(rects[0].get('height')))
    test.assertAlmostEqual(xs[0]+xs[1]+width,24)
    test.assertGreater(xs[1]-xs[0]-width,stroke)

class IconTests(unittest.TestCase):
    def test_size_variants_never_add_badges_or_change_shapes(self):
        for name in ['settings','save','trainer','mod','extensions','about']:
            with self.subTest(icon=name):
                full=ET.parse(ROOT/f'src/icons/line/{name}.svg').getroot()
                small=ET.parse(ROOT/f'src/icons/line/small/{name}.svg').getroot()
                self.assertEqual([ET.tostring(x) for x in full],[ET.tostring(x) for x in small])

    def test_all_current_mod_monochrome_paths_have_four_equal_blocks(self):
        for rel in ['src/icons/line/mod.svg','src/icons/line/small/mod.svg','src/icons/mono/mod.svg']:
            with self.subTest(path=rel):assert_equal_grid(self,ROOT/rel)

    def test_regenerating_cannot_restore_the_old_larger_corner(self):
        with tempfile.TemporaryDirectory() as tmp:
            out=Path(tmp)/'line'
            subprocess.run([sys.executable,str(ROOT/'scripts/draw_line_icons.py'),'--out',str(out)],check=True,capture_output=True)
            for generated in out.rglob('*.svg'):
                rel=generated.relative_to(out)
                self.assertEqual(generated.read_bytes(),(ROOT/'src/icons/line'/rel).read_bytes(),str(rel))
            for rel in ['mod.svg','small/mod.svg']:assert_equal_grid(self,out/rel)
            mono=Path(tmp)/'mono'
            subprocess.run([sys.executable,str(ROOT/'scripts/make_mono_icons.py'),'--source',str(out),'--out',str(mono)],check=True,capture_output=True)
            assert_equal_grid(self,mono/'mod.svg')
            for generated in mono.glob('*.svg'):
                self.assertEqual(generated.read_bytes(),(out/generated.name).read_bytes())
                self.assertEqual(generated.read_bytes(),(ROOT/'src/icons/mono'/generated.name).read_bytes())

    def test_all_svg_resources_parse_without_duplicate_attributes(self):
        files=list((ROOT/'public/icons').glob('*.svg'))+list((ROOT/'src/icons').rglob('*.svg'))
        self.assertGreaterEqual(len(files),25)
        for p in files:
            with self.subTest(path=p):ET.parse(p)

if __name__=='__main__':unittest.main()
