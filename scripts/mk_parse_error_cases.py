# Writes the inputs of tests/parse_errors. Regenerate the expected output
# with the reference HLint: cd tests/parse_errors && hlint inputs --json -j1 > expected.json
import os
cases = []
def add(pre, srcs):
    for s in srcs:
        cases.append(pre + "module M where\n" + s + "\n")
ORD = "{-# LANGUAGE OverloadedRecordDot, LambdaCase, RecursiveDo #-}\n"
add(ORD, ['f [x | x <- y] = 1', 'f (mdo { x }) = 1', 'f (do { x }) = 1', 'f (do { x; y.z }) = 1', 'f (\\x -> y.z) = 1',
  'f (case x of { _ -> y.z }) = 1', 'f (if a.b then c else d.e) = 1', 'f (let x = a.b in y) = 1', 'f [a.b ..] = 1',
  'f (\\case { _ | a.b -> c }) = 1', 'f (R { a = b.c, d = (\\x -> x) }) = 1', 'f (x { a = b.c }) = 1', 'f (do { rec { a.b } }) = 1',
  'f = )', 'f = "abc', 'f x = x +', 'fooooooooooooooooooooo = )', 'foooooooooooooooooooooooooo = )'])
PAT = "{-# LANGUAGE OverloadedRecordDot, LambdaCase, RecursiveDo, ViewPatterns, BangPatterns, TupleSections #-}\n"
add(PAT, ['f (x { a = 1, .. }) = 1', 'f (R { a.b = 1 }) = 1', 'f (x { a.b = 1 }) = 1', 'f (R { M.a = 1 }) = 1', 'g = x { a = 1, .. }',
  'g = R { a.b = 1 }', 'f [g x, h y] = 1', 'f (a, g x) = 1', 'f (a, , g x) = 1', 'f (g x, ) = 1', 'f x@(g y) = 1', 'f ~(g y) = 1',
  'f !(g y) = 1', 'f (v -> g y) = 1', 'f (g y :: Int) = 1', 'f (R { a = g y }) = 1', 'f (x : g y) = 1', 'f [x + 1] = 1',
  'f (Just (-x)) = 1', 'f [a] [g x] = 1', 'f (g x) [g y] = 1', 'x `op` [g y] = 1', 'f [(g x)] = 1',
  'main = do { [g x] <- y; return () }', 'main = case x of { [g y] -> 1 }', 'main = \\[g x] -> 1',
  'main = do { x { a = 1, .. } <- y; z }', 'main = do { x { a.b = 1 } <- y; z }', 'g = x { a = 1, .. } where h = )',
  'g = case x { a = 1, .. } of { _ -> 1 }', 'g = [x | x { a = 1, .. } <- y]', 'g = \\(x { a.b = 1 }) -> 1',
  'g = do { x { a = 1, .. }; y }', 'g = f (x { a = 1, ..}) (y { a.b = 2 })'])
ORU = "{-# LANGUAGE OverloadedRecordUpdate, RebindableSyntax, OverloadedRecordDot #-}\n"
add(ORU, ['f (x { a = 1, .. }) = 1', 'f (x { a.b = 1 }) = 1', 'f (x { M.a = 1 }) = 1', 'g = x { M.a = 1 }', 'g = x { a.b = 1 }'])
add("", ['too_much :: [`Int] -> Bool', 'type CInt = #{C Int', 'type CInt = +{C Int', 'type T = + Int', 'type T = `Foo` Int',
  'type T = A.+ Int', 'type T = (+)', 'type T = a + (+ b)', 'f :: + -> Int', 'data T = + Int', 'data T = Int + ', 'type T = M.`Foo`',
  "type T = ': Int", "type T = ':+ Int", 'bar = (+ 1, +)', 'bar = (1, +)', 'bar = (1, + 2)', 'bar = (# 1, #)', 'bar = [1, +]',
  'bar = [+]', 'bar = (1, +, 2)', 'bar = (- 1, -)', 'insertAfter cur@(N (v, prev,#{ val, next)) i = 1', 'bar = (1, `f`)',
  'bar = [x | x <- +]', 'bar = (+ +)', 'f :: Extens family ion -> String', 'f :: role -> Int', 'f family = family',
  'data T family = T', 'class C a | a -> family', 'f :: forall k1 k2 (a.. :: k1 -> k2) (b :: k1) . a', 'f :: forall (A :: k) . a',
  'f x = ( -> error)', 'f x = (->)', 'f ( -> a) = 1', 'x = "ab\\on"', 'x = "ab\\o"', 'x = "ab\\xg"', 'x = "ab\\SX"', 'x = "ab\\^1"',
  'x = case x of { return x; }', 'f x = case x of { A; f y; B -> 1 }', 'f (A; B) = 1'])
add("{-# LANGUAGE DataKinds #-}\n", ["f = g :: ' (MkAge i)", "type T = '(Int)", "type T = '(Int,)"])
add("{-# LANGUAGE Haskell2010 #-}\n", ['f x = case x of { A; B -> 1 }', 'f (A; B) = 1'])
add("{-# LANGUAGE RecordWildCards, TransformListComp #-}\n", ['recs3 = [a | Rec {..} <- [Rec 1], then group b \\cases y a using groupWith]',
  'x = [a | a <- b, then group by a using groupWith]', 'x = [a | a <- b, then group x]'])
add("{-# LANGUAGE TypeFamilies #-}\n", ['instance Foo X where\n  data Bar X : a }', 'data T : a = T', 'class a : b', 'type family a : b',
  'data instance a : b = X', 'type instance a : b = X', 'type instance (a, b) = X', 'data LlvmStatement * ordering : Ordering requirement'])
add("{-# LANGUAGE MultilineStrings #-}\n", ['x = """-- asdf"""\ny = 1', 'x = """   """', 'x = """a" """', 'x = """ \tfoo"""',
  'x = """a\tb"""', 'x = """a "b"-- c"""\ny = "d"', 'x = """--- x"""\ny = 2', 'x = """a\\qb"""', 'x = """\\1234567"""',
  'x = """a""""', 'x = """\n   SELECT 1 -- c\n   FROM t\n   """'])
add("{-# LANGUAGE Arrows, QualifiedDo #-}\n", ['ifA c t e = proc i -> do x <- empty c -< i; if x then e -< i else t -< i\n  mapL :: ([b] -> [c]) -> (a `arr` b) -> (a `arr` c)',
  'f = proc x -> (g -< x) :: Int', 'f = proc x -> -(g -< x)', 'f = proc x -> mdo { g -< x }', 'f = proc x -> [y | y <- x]', 'f = proc x -> y@(g -< x)'])
for h in ['{-# LANGUAGE ExplicitLevelImports #-}\n{-# LANGUAGE Te module #-}\n', '{-# LANGUAGE Safe, Unsafe #-}\n{-# LANGUAGE Te module #-}\n',
          '{-# LANGUAGE Impr-- edicativeTypes #-}\n{-# OPTIONS_GHC -Wno-x-partial #-}\n', '{-# LANGUAGE QuantifiedConstrai}nts #-}\n',
          '{-# LANGUAGE ExplicitLevelImports #-}\n{-# OPTIONS_GHC "a #-}\n', '{-# LANGUAGE CPP #-}\n#if ;__GLASGOW_HASKELL__ >= 1001\n#endif\n']:
    cases.append(h + "module M where\nx = 1\n")
cases.append('{-# LANGUAGE TemplateHaskell #-}\nmodule M where\n$([d| f = 1\n       where\n       g :: Int\n    |])\n')
add("{-# LANGUAGE NoViewPatterns #-}\n", ['f (a -> b) = 1', 'f (a -> g x) = 1', 'f (Just (a -> b)) = 1'])
add("{-# LANGUAGE PatternSynonyms #-}\n", ['pattern Head,', 'pattern Head, Tail\nx = 1', 'pattern Head, x :: Int'])
add("", ['type A,\nx = 1', 'type A, b :: Type', 'f (forall rep (mb :: TYPE rep) (mc :: TYPE rep) (md :: TYPE rep). () -> mb -> mc) = 1'])
add("{-# LANGUAGE Arrows, UnboxedSums #-}\n", ['f = proc x -> (_ -< _,\n               _ -< _,\n            _)', 'f = proc x -> [g -< x, y]', 'f = proc x -> (# g -< x | #)'])
add("{-# LANGUAGE DataKinds, TypeFamilies, UnboxedTuples #-}\n", ["class Eq a => 'TC a where", "data a ':+ b = X", "x :: (# Int, Int | Int #)"])
for h in ['{-# OPTIONS_GHC -Wno- data orphans #-}', '{-# OPTIONS_GHC -Werror= #-}', '{-# OPTIONS_GHC -fmax-errors=x #-}', '{-# OPTIONS_GHC -j0 #-}',
          '{-# OPTIONS_GHC -o #-}', '{-# OPTIONS_GHC -XSafe -XUnsafe #-}', '{-# OPTIONS_GHC -fno-safe-haskell -XSafe -XUnsafe #-}',
          '{-# OPTIONS_GHC -DFOO="bar baz" -Wno- #-}', '{-# OPTIONS_GHC ["-Wno-", "-W"] #-}', '{-# OPTIONS_GHC "a"b #-}', '{-# OPTIONS_GHC\n  -Wno- #-}']:
    cases.append(h + "\nmodule M where\nx = 1\n")
add("{-# LANGUAGE NoBangPatterns, NoBlockArguments, NoDoAndIfThenElse, NoUnboxedSums #-}\n", ['f (+ x) = 1', 'f !x = 1', 'f (x | ) = 1', 'f = g do { x } y', 'f = if a; then b; else c'])
add("{-# LANGUAGE RecordWildCards, PatternSynonyms #-}\n", ['x = R { a = 1, }', 'f R { a = 1, } = 1', 'data R = R { a :: Int, }', 'pattern P {a, } = (a, b)', 'pattern P {} = (a, b)'])
add("", ['{-# LINE 8 "a.hs"[| #-}\nx = 1', '{-# LINE 8 "a.hs" #-}\nx = )', '{-# LINE x "a.hs" #-}\nx = 1', '{-# LINE 8"a.hs" #-}\nx = 1',
  '{-# LINE 8 "a.hs" -- c\nx = 1', '{-# LINE 8 "a.hs" "b.hs" #-}\nx = )', '{-# LINE 8 "" #-}\nx = )', '{-# LINE 8 "." #-}\nx = (1)', '{-# LINE 8 "./a//b.hs" #-}\nx = (1)'])
add("{-# LANGUAGE TypeFamilies, TypeFamilyDependencies #-}\n", ['class C a where\n  type Plugh a |c b', 'class C a where\n  type F a :: Type | a -> b', 'type family F a | a -> b'])
add("{-# LANGUAGE TypeFamilies, ImplicitParams #-}\n", ['data instance frob x = Mod173_Aux.nub (x::[Int])', 'data family a b :: )', 'class C a where\n  data a b :: )',
  'f g True = let ?x  ?x + 1\n           in f g g False', 'f = let ?x in 1', 'x = (1 | ) where y = )', 'x = (1 |)\ny = )', 'x = [(1 | ), (|2)]'])
cases.append('{-# LANGUAGE DataKi\u00a0nds #-}\nmodule M where\n')
add("{-# LANGUAGE CPP, TypeFamilies, CApiFFI, ImplicitParams #-}\n", ['x = (__GLASGOW_HASKELL__)', "d4 = '(#,,#)", "d4 = '(+,)", "d4 = '(M.+)",
  'class QA a where\n   type QRep a = QRep (Maybe\nx = 1', 'class C a where\n  type F a = r |', 'foreign import capi "wrapper"::\n  )',
  'foreign import capi "wrapper" f :: Int\nx = )', 'import M ( default:T )', 'f3 :: ((?lo=c :: CallStack) => () -> IO ()) -> IO f3', 'f :: [?x]'])
add("{-# LANGUAGE CPP #-}\n", ['#line x', '#line  x  y', '#line', '#define F(a', '#define F(a b) a\ny = 1', '#if FOO(4\nx = 1\n#endif', '#if FOO(,)\nx = 1\n#endif',
  '#if FOO()\nx = 1\n#endif', '#if FOO (4) || 1\nx = 1\n#endif', '#if 1 2\nx = 1\n#endif'])
add("{-# LANGUAGE NoCPP #-}\n", ['#line x', '#line 5', '# 5 "f.hs"\nx = )', '#lines', '#foo', 'f = do\n#foo\n  1', 'f = do\n#! x\n  1'])
add("", ['f = do\n    let spin :: Int -> I family nt -> ST s ()\n    return ()', 'data T = A\n  | {-# UNPACK #-} !Doub forall le', 'data T = {-# NOUNPACK #-} !Int Int',
  'data T = {-# NOUNPACK #-} Int Int'])
cases.append('{-# LANGUAGE Overload\n{-# L')
add("{-# OPTIONS_GHC -XTypeFamilies #-}\n", [' %1 f :: Int\nf = 1', ' %1 f\nf = 1', 'f x\ng = 1', 'f = \\ -> 1', 'f = g (\\ -> 1) (\\ -> 2)',
  'yyy = (Tfo (-0.0018#)  (-0.8207#)\n  (-0.7904      (0.9634#)   (0.1517#)   (0.2209#)   (0.0073#)   (8.4030#)   (0.6232#)   (0.6232#)   (0.6232#)   (0.6232#)) = 1'])
for h in ['{-# OPTIONS_GHC -fforce-recomp -O2\u2200 -fmax-worker-args=1 #-}', '{-# OPTIONS_GHC -DX="\u00e9" -Wno- #-}']:
    cases.append(h + "\nmodule M where\nx = 1\n")
add("{-# LANGUAGE LambdaCase, ExplicitNamespaces, TemplateHaskell #-}\n", ['f = \\cases -\nx = 1', 'f = \\cases - 1 -> 2', 'f = \\cases\n  -\nx = 1', "x = ''(*)", 'type (*) :: Type'])
cases.append('{-# LANGUAGE ExplicitNamespaces #-}\nmodule M (type (*)) where\n')
add("{-# LANGUAGE CPP, TypeFamilies, MagicHash #-}\n", ['add :: Int\n    -> Int (\n    -> Int', 'x :: [Char] (-> [Char] -> [Char])', '{-# INLINE (- do ) #-}',
  'type family L a b where\n  +L Int Int = Bool', 'x = (+ 1 +)', 'f = case x of\n    (# r #) -> 1', 'x = (+ 1 `f`)', '#ifdef X\n#elif ||\n#endif', '#if 0\nx\n#elif ||\n#endif'])
for h in ['{-# OPTIONS_GHC @nonexistent #-}', '{-# OPTIONS_GHC -o #-}\n{-# OPTIONS_GHC @ #-}']:
    cases.append(h + "\nmodule M where\nx = 1\n")
add("{-# LANGUAGE TemplateHaskell, TypeFamilies #-}\n", ['x = [d|\n ;  y = 1 |]', 'x = [d| ; |]', 'class Cls a where\n    type Typ a\n    type qualified Typ a = Maybe',
  'f = do\n  let x = 1 in\n \u201c y', 'f = do\n\u201cx', 'x = 1\n\u201c'])
add("{-# LANGUAGE GADTs, UnboxedTuples, LinearTypes, NoViewPatterns #-}\n", ['data T where\n [ NoObservation :: T', 'data T where\n  [] :: T', 'data T where\n  () :: T', 'data T where\n  (# #) :: T',
  'f (SubRange (lowerrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrr, upperrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrr) %1 -> value) = 1'])
d = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'tests', 'parse_errors', 'inputs')
for f in os.listdir(d): os.remove(os.path.join(d, f))
for i, c in enumerate(cases):
    open(os.path.join(d, f'E{i:03d}.hs'), 'w').write(c)
print(len(cases))
bin_cases = [
    b'module M where\nx = 1\x00\n',
    b'module M where\nx = "\xed\xa0\x80"\n',
    b'module M where\nx = 9d\xf0\xa3\x8aq\xba\xedkx\n',
    b'\xef\xbb\xbfmodule M where\nx = (1)\n',
    b'module M where\r\nx = (1)\r\ny = 2\r\n',
]
for i, c in enumerate(bin_cases):
    open(os.path.join(d, f'B{i:03d}.hs'), 'wb').write(c)
