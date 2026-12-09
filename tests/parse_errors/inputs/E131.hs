{-# LANGUAGE Arrows, QualifiedDo #-}
module M where
f = proc x -> mdo { g -< x }
