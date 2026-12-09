{-# LANGUAGE OverloadedRecordDot, LambdaCase, RecursiveDo, ViewPatterns, BangPatterns, TupleSections #-}
module M where
main = do { x { a = 1, .. } <- y; z }
