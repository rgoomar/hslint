{-# LANGUAGE MonadComprehensions #-}
foo = [x | False, x <- [1 .. 10]]
