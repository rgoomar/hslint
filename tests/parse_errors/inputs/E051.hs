{-# LANGUAGE OverloadedRecordDot, LambdaCase, RecursiveDo, ViewPatterns, BangPatterns, TupleSections #-}
module M where
g = f (x { a = 1, ..}) (y { a.b = 2 })
