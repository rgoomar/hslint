{-# LANGUAGE OverloadedRecordDot, LambdaCase, RecursiveDo, ViewPatterns, BangPatterns, TupleSections #-}
module M where
g = \(x { a.b = 1 }) -> 1
